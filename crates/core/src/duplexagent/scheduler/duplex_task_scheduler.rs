//! Sinks Java `DuplexTaskScheduler extends TaskScheduler` (1020 lines) as a
//! **standalone struct** (Approach C), NOT a `TaskScheduler` subtype.
//!
//! # Why standalone (not base-subtype / trait-object)
//!
//! Java `DuplexTaskScheduler` rewrites the task-execution path
//! (`executeTask`/`scheduleLoop`/`pauseTask`/`cancelTask`) with a
//! [`TaskScopedAgentSessionApi`] + `taskSessions` session model that DIVERGES from
//! base [`crate::controller::modules::task_scheduler::TaskScheduler`]'s concrete
//! `Session` + `&mut Session`. The parallel-support calls
//! (`set_current_task`/`clear_current_task`/`write_stream_for_task`) are typed
//! against `&TaskScopedAgentSessionApi` (Phase 2 collapsed Java `instanceof
//! TaskScoped` to static typing). Composition would reuse almost nothing; a
//! trait-object base refactor (`Arc<dyn TaskSchedulerApi>`) would risk the sunk
//! single-agent path. There is no polymorphic consumer that needs a shared
//! `TaskSchedulerApi` trait (sink rule: only sink existing Java capabilities),
//! so no such trait is introduced.
//!
//! # Executor seam unification
//!
//! Base rust [`TaskExecutor`](crate::controller::modules::task_executor::TaskExecutor)
//! uses `execute_ability(&self, task_id, &mut Session)` (single-agent). Duplex
//! needs `&AgentSessionApi`. So a separate [`DuplexTaskExecutor`] trait is
//! defined (see [`duplex_task_executor`]); `ReActTaskExecutor` impls it.
//!
//! # Pre-built executors (not factory) — faithful deviation
//!
//! Java resolves executors per-task via
//! `TaskExecutorRegistry.getTaskExecutor(type, deps)` (builder consuming
//! `TaskExecutorDependencies`). Rust uses pre-registered `Arc<dyn
//! DuplexTaskExecutor>` because (a) `ReActTaskExecutor` only reads long-lived
//! shared Arcs (`task_manager`, `context_engine`) + `react_loop`/`owner_agent`
//! (no per-task deps state), semantically equivalent; (b)
//! `TaskExecutorDependencies.event_queue` is `Arc<EventQueue>` (base) but
//! duplex has `Arc<ParallelEventQueue>` (type mismatch). This drops the Java
//! `contextEngine` field, but the `abilityManager` is now used: the execute
//! pipeline resolves the async-task result sink from it (see
//! [`TaskExecutePipeline`](super::task_execute_pipeline) — the old `sink=None`
//! collapse is gone).
//!
//! # Module split (mirrors Java sibling classes)
//!
//! Java `DuplexTaskScheduler` was refactored into four sibling classes in the
//! gold tree (`SchedulerSessionRegistry` / `BackgroundCompletionPinPolicy` /
//! `TaskLifecyclePublisher` / `TaskExecutePipeline` + the scheduler shell). The
//! rust port follows the same boundaries this file used to hold, delegating
//! session tables, pin policy, lifecycle publishing, and the execute pipeline
//! to their own modules. This shell keeps the live loop (`start`/`stop`/
//! `schedule_loop`), pause/cancel, and the accessors.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, RwLock};
use tokio::task::JoinHandle;

use crate::common::exception::BaseError;
use crate::context::context_engine::ContextEngine;
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::ControllerOutputChunk;
use crate::controller::task::{Task, TaskFilter, TaskStatus};
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_config_support as config_support;
use crate::duplexagent::base::ua_turn_seq_support;
use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
use crate::duplexagent::scheduler::background_completion_pin_policy::BackgroundCompletionPinPolicy;
use crate::duplexagent::scheduler::duplex_task_executor::{
    DuplexTaskExecutor, DuplexTaskExecutorRegistry,
};
use crate::duplexagent::scheduler::parallel_event_queue::ParallelEventQueue;
use crate::duplexagent::scheduler::scheduler_session_registry::SchedulerSessionRegistry;
use crate::duplexagent::scheduler::task_execute_pipeline::TaskExecutePipeline;
use crate::duplexagent::scheduler::task_lifecycle_publisher::TaskLifecyclePublisher;
use crate::duplexagent::ua::session_ua_gate::SessionUaGate;
use crate::session::agent_session::{AgentSessionApi, TaskScopedAgentSessionApi};
use crate::agent_base::agent_card::AgentCard;

/// A running task entry — mirrors Java inner class `RunningTaskEntry`
/// `{executor, taskThread, sessionId}`.
#[derive(Default)]
pub(crate) struct RunningTaskEntry {
    pub(crate) session_id: String,
    pub(crate) executor: Option<Arc<dyn DuplexTaskExecutor>>,
    pub(crate) handle: Option<JoinHandle<()>>,
}

impl RunningTaskEntry {
    pub(crate) fn new(session_id: impl Into<String>) -> Self {
        Self {
            session_id: session_id.into(),
            executor: None,
            handle: None,
        }
    }
}

/// Standalone duplex task scheduler — mirrors Java `DuplexTaskScheduler`.
///
/// Holds `Arc<TaskScopedAgentSessionApi>` sessions (NOT `Arc<AgentSessionApi>`)
/// because the parallel-support methods are typed against
/// `&TaskScopedAgentSessionApi`.
pub struct DuplexTaskScheduler {
    config: Arc<RwLock<DuplexControllerConfig>>,
    task_manager: Arc<AsyncTaskManager>,
    event_queue: Arc<ParallelEventQueue>,
    card: AgentCard,
    executor_registry: Arc<DuplexTaskExecutorRegistry>,
    session_registry: Arc<SchedulerSessionRegistry>,
    pin_policy: Arc<BackgroundCompletionPinPolicy>,
    lifecycle_publisher: Arc<TaskLifecyclePublisher>,
    execute_pipeline: Arc<TaskExecutePipeline>,
    /// Task id -> running entry (mirrors Java `runningTasks`).
    running_tasks: Arc<Mutex<HashMap<String, RunningTaskEntry>>>,
    session_ua_gate: Arc<RwLock<Option<Arc<SessionUaGate>>>>,
    /// Whether the live loop is running (mirrors Java `running`).
    running: Arc<AtomicBool>,
    pub(in crate::duplexagent) session_bridge:
        std::sync::OnceLock<Arc<crate::duplexagent::session_bridge::SessionBridge>>,
}

impl DuplexTaskScheduler {
    /// Mirrors Java `DuplexTaskScheduler(config, taskManager, contextEngine,
    /// abilityManager, eventQueue, card)`. `contextEngine` is threaded to the
    /// execute pipeline so a background checkpoint round can persist its message
    /// snapshot (Java's `postRunBackgroundCheckpoint` runs `session.postRun()`
    /// whose checkpointer saves the session's messages; the rust
    /// `snapshot_builder` closure must capture those messages, which live in the
    /// engine). `abilityManager` is kept and shared with the controller-side
    /// agent (the async-task result sink lives there, used by the execute
    /// pipeline on background-completion failure).
    pub fn new(
        config: DuplexControllerConfig,
        task_manager: Arc<AsyncTaskManager>,
        event_queue: Arc<ParallelEventQueue>,
        card: AgentCard,
        ability_manager: Arc<DuplexAbilityManager>,
        context_engine: Arc<Mutex<ContextEngine>>,
    ) -> Self {
        let config = Arc::new(RwLock::new(config));
        let executor_registry = Arc::new(DuplexTaskExecutorRegistry::new());
        let running_tasks: Arc<Mutex<HashMap<String, RunningTaskEntry>>> =
            Arc::new(Mutex::new(HashMap::new()));

        let session_registry = Arc::new(SchedulerSessionRegistry::new());
        let session_ua_gate: Arc<RwLock<Option<Arc<SessionUaGate>>>> =
            Arc::new(RwLock::new(None));
        let pin_policy = Arc::new(BackgroundCompletionPinPolicy::new(
            Arc::clone(&task_manager),
            Arc::clone(&running_tasks),
        ));
        let lifecycle_publisher = Arc::new(TaskLifecyclePublisher::new(
            Arc::clone(&config),
            Arc::clone(&task_manager),
            Arc::clone(&event_queue),
            card.clone(),
            Arc::clone(&session_registry),
            Arc::clone(&session_ua_gate),
        ));
        let execute_pipeline = Arc::new(TaskExecutePipeline::new(
            Arc::clone(&config),
            Arc::clone(&task_manager),
            Arc::clone(&executor_registry),
            Arc::clone(&ability_manager),
            Arc::clone(&context_engine),
            Arc::clone(&lifecycle_publisher),
            Arc::clone(&running_tasks),
            Arc::clone(&pin_policy),
        ));

        Self {
            config,
            task_manager,
            event_queue,
            card,
            executor_registry,
            session_registry,
            pin_policy,
            lifecycle_publisher,
            execute_pipeline,
            running_tasks,
            session_ua_gate,
            running: Arc::new(AtomicBool::new(false)),
            session_bridge: std::sync::OnceLock::new(),
        }
    }

    // ---- accessors / setters ----

    /// Mirrors Java `getConfig()` (returns a cloned snapshot).
    pub async fn get_config(&self) -> DuplexControllerConfig {
        self.config.read().await.clone()
    }

    /// Mirrors Java `setConfig(ControllerConfig)`. Accepts a full
    /// `DuplexControllerConfig` (the duplex variant) to preserve parallel/UA
    /// flags.
    pub async fn set_config(&self, config: DuplexControllerConfig) {
        *self.config.write().await = config;
    }

    pub fn task_manager(&self) -> Arc<AsyncTaskManager> {
        Arc::clone(&self.task_manager)
    }

    pub fn event_queue(&self) -> Arc<ParallelEventQueue> {
        Arc::clone(&self.event_queue)
    }

    pub fn card(&self) -> &AgentCard {
        &self.card
    }

    pub fn executor_registry(&self) -> Arc<DuplexTaskExecutorRegistry> {
        Arc::clone(&self.executor_registry)
    }

    /// Mirrors Java `getTaskExecutorRegistry()` (returns the registry for
    /// external pre-registration of executors).
    pub fn get_task_executor_registry(&self) -> Arc<DuplexTaskExecutorRegistry> {
        Arc::clone(&self.executor_registry)
    }

    /// Convenience: register a pre-built executor for a task type — mirrors
    /// the registry population the Java factory would perform lazily.
    pub async fn register_executor(&self, task_type: &str, executor: Arc<dyn DuplexTaskExecutor>) {
        self.executor_registry
            .register_executor(task_type, executor)
            .await;
    }

    /// Mirrors Java `setSessionUaGate(SessionUaGate)`. `None` clears it.
    pub async fn set_session_ua_gate(&self, gate: Option<Arc<SessionUaGate>>) {
        *self.session_ua_gate.write().await = gate;
    }

    /// Mirrors Java `setBackgroundCompletionPinReleaser(Consumer)`. `None`
    /// clears it (delegates to the pin policy).
    pub async fn set_background_completion_pin_releaser(
        &self,
        releaser: Option<Arc<dyn Fn(&TaskScopedAgentSessionApi) + Send + Sync>>,
    ) {
        self.pin_policy.set_releaser(releaser).await;
    }

    // ---- session registration (delegates to SchedulerSessionRegistry) ----

    /// Mirrors Java `sessions.put(sessionId, session)`.
    pub async fn register_session(
        &self,
        session_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) {
        self.session_registry
            .register_session(session_id, session)
            .await;
    }

    /// Mirrors Java `getSessions().putIfAbsent(sessionId, session)`: register a
    /// session only when it is absent, preserving a live-stream session over a
    /// late/background re-registration. Used by the synthetic-event publish path
    /// so a publish after the chat stream closed can re-register the session.
    pub async fn register_session_if_absent(
        &self,
        session_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) {
        self.session_registry
            .register_session_if_absent(session_id, session)
            .await;
    }

    /// Mirrors Java `sessions.remove(sessionId)`.
    pub async fn remove_session(&self, session_id: &str) -> Option<Arc<TaskScopedAgentSessionApi>> {
        self.session_registry.remove_session(session_id).await
    }

    /// Mirrors Java `getSessions()` (returns the session ids).
    pub async fn get_sessions(&self) -> Vec<String> {
        self.session_registry.get_sessions().await
    }

    /// Read-only session lookup by id (does not remove, unlike
    /// `remove_session`). Used by the mcp.task direct-connection chain to
    /// resolve the owned `Arc<TaskScopedAgentSessionApi>` for an in-flight task.
    pub async fn get_session(&self, session_id: &str) -> Option<Arc<TaskScopedAgentSessionApi>> {
        self.session_registry.get_session(session_id).await
    }

    /// Mirrors Java `registerTaskSession(taskId, session)`.
    pub async fn register_task_session(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) {
        self.session_registry
            .register_task_session(task_id, session)
            .await;
    }

    /// Mirrors Java `unregisterTaskSession(taskId)`.
    pub async fn unregister_task_session(&self, task_id: &str) {
        self.session_registry.unregister_task_session(task_id).await;
    }

    /// Mirrors Java `resolveSessionForTask(task)`:
    /// `taskSessions.get(taskId)` else `sessions.get(sessionId)`.
    pub async fn resolve_session_for_task(
        &self,
        task: &Task,
    ) -> Option<Arc<TaskScopedAgentSessionApi>> {
        self.session_registry.resolve_session_for_task(task).await
    }

    /// Resolve the primary session for a session id (mirrors Java
    /// `sessions.get(sessionId)`). Used by `RoutingEventHandler` to recover the
    /// live session from the `session_id` carried by `EventHandlerInput`: rust
    /// `EventHandlerInput` carries only `session_id` (no session reference),
    /// unlike Java `EventHandlerInput.getSession()`.
    pub async fn resolve_session(
        &self,
        session_id: &str,
    ) -> Option<Arc<TaskScopedAgentSessionApi>> {
        self.session_registry.resolve_session(session_id).await
    }

    // ---- pure helpers ----

    /// Mirrors Java static `isBackgroundCheckpointRound(Task)`: a background
    /// completion, remote-delegation progress, or MCP async progress task.
    pub fn is_background_checkpoint_round(task: &Task) -> bool {
        BackgroundCompletionPinPolicy::is_background_checkpoint_round(task)
    }

    /// Mirrors Java `isSessionUaAtomicityEnabled(config)` resolved against the
    /// current config snapshot.
    async fn is_session_ua_atomicity_enabled(&self) -> bool {
        config_support::is_session_ua_atomicity_enabled(Some(&*self.config.read().await))
    }

    /// Mirrors Java `isParallelSessionQueriesEnabled(config)`.
    async fn is_parallel_session_queries_enabled(&self) -> bool {
        config_support::is_parallel_session_queries_enabled(Some(&*self.config.read().await))
    }

    /// Mirrors Java `isGlobalConcurrencyLimitReached()`:
    /// `limit > 0 && runningTasks.size() >= limit`.
    pub async fn is_global_concurrency_limit_reached(&self) -> bool {
        let limit = self.config.read().await.base.max_concurrent_tasks;
        if limit == 0 {
            return false;
        }
        let count = self.running_tasks.lock().await.len() as u32;
        count >= limit
    }

    /// Mirrors Java `hasRunningTaskForSession(sessionId)`.
    pub async fn has_running_task_for_session(&self, session_id: &str) -> bool {
        self.running_tasks
            .lock()
            .await
            .values()
            .any(|e| e.session_id == session_id)
    }

    /// Mirrors Java `mustWaitForSessionSlot(sessionId)`:
    /// `!isParallelSessionQueriesEnabled(config) && hasRunningTaskForSession(sessionId)`.
    pub async fn must_wait_for_session_slot(&self, session_id: &str) -> bool {
        !self.is_parallel_session_queries_enabled().await
            && self.has_running_task_for_session(session_id).await
    }

    /// Mirrors Java `areAllTasksCompleted(sessionId)`. Empty session-task list
    /// -> `true` (Java logs a warning + returns true).
    pub async fn are_all_tasks_completed(&self, session_id: &str) -> bool {
        self.lifecycle_publisher.are_all_tasks_completed(session_id).await
    }

    /// Mirrors Java `hasActiveForegroundWork(sessionId, excludingTaskId)`.
    ///
    /// A running task whose lookup is empty (task gone from the manager but
    /// still in `runningTasks`) counts as foreground (Java:
    /// `running.isEmpty() || !isBackgroundCheckpointRound(running.get(0))`).
    pub async fn has_active_foreground_work(
        &self,
        session_id: &str,
        excluding_task_id: Option<&str>,
    ) -> bool {
        self.pin_policy
            .has_active_foreground_work(session_id, excluding_task_id)
            .await
    }

    /// Mirrors Java `markUaTurnSkippedIfNeeded(task)`: under UA atomicity, mark
    /// the task's UA turn skipped (cancelled) so waiters proceed. Java has no
    /// task-id gate — only the UA flag, the gate, and the turn sequence.
    pub async fn mark_ua_turn_skipped_if_needed(&self, task: &Task) {
        if !self.is_session_ua_atomicity_enabled().await {
            return;
        }
        let gate = self.session_ua_gate.read().await.clone();
        let Some(gate) = gate else {
            return;
        };
        let ua_turn_seq = ua_turn_seq_support::resolve_ua_turn_seq_task(task);
        if ua_turn_seq < 0 {
            return;
        }
        gate.mark_skipped(&task.session_id, ua_turn_seq, "cancelled");
    }

    // ---- background-completion pin release (delegates to the pin policy) ----

    /// Mirrors Java `clearDeferredBackgroundPinReleases(sessionId)`.
    pub async fn clear_deferred_background_pin_releases(&self, session_id: &str) {
        self.pin_policy.clear_deferred(session_id).await;
    }

    /// Mirrors Java `releaseBackgroundCompletionPinIfNeeded(taskId, session)`:
    /// for a background-checkpoint task with no active foreground work, release
    /// the pin once; if foreground work remains, defer (increment count) and
    /// flush later. For a non-background task, just attempt a flush.
    pub async fn release_background_completion_pin_if_needed(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
    ) {
        self.pin_policy.release_if_needed(task_id, session).await;
    }

    /// Mirrors Java `hasActiveForegroundWork`-derived idle check (used by 2b).
    pub async fn has_active_foreground_work_for(&self, session_id: &str) -> bool {
        self.pin_policy
            .has_active_foreground_work(session_id, None)
            .await
    }

    /// Read-only peek at a session's deferred pin-release count (test observer;
    /// delegates to the pin policy).
    pub(crate) async fn deferred_count(&self, session_id: &str) -> u32 {
        self.pin_policy.deferred_count(session_id).await
    }

    // ---- publish path (delegates to the lifecycle publisher) ----

    /// Mirrors Java `writeTaskStream(session, taskId, chunk)`: parallel mode
    /// routes through the task-scoped writer; otherwise writes to the session
    /// stream directly.
    async fn write_task_stream(
        &self,
        session: &TaskScopedAgentSessionApi,
        task_id: &str,
        chunk: &ControllerOutputChunk,
    ) -> Result<(), BaseError> {
        self.lifecycle_publisher
            .write_stream(session, task_id, chunk)
            .await
    }

    /// Mirrors Java `publishTaskEvent(taskId, session, chunk)`.
    async fn publish_task_event(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
        chunk: &ControllerOutputChunk,
    ) {
        self.lifecycle_publisher
            .publish_task_event_safely(task_id, session, chunk)
            .await;
    }

    /// Mirrors Java `publishTaskEventSafely(taskId, session, chunk)`: a thin
    /// try/catch wrapper.
    async fn publish_task_event_safely(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
        chunk: &ControllerOutputChunk,
    ) {
        self.lifecycle_publisher
            .publish_task_event_safely(task_id, session, chunk)
            .await;
    }

    /// Mirrors Java `ensureSessionCompletionSignal(sessionId)`.
    pub async fn ensure_session_completion_signal(&self, session_id: &str) {
        self.lifecycle_publisher
            .ensure_session_completion_signal(session_id)
            .await;
    }

    /// Mirrors Java `handleTaskExecutionFailure(taskId, session, errorMessage)`:
    /// mark the task FAILED, write+publish a `task_failed` chunk, then notify
    /// background-completion failure.
    pub async fn handle_task_execution_failure(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
        error_message: &str,
    ) {
        self.execute_pipeline
            .handle_task_execution_failure(task_id, session, error_message)
            .await;
    }

    /// Mirrors Java `notifyBackgroundCompletionFailure(taskId, session,
    /// errorMessage)`: for a background-completion task, fail the deferred A2A
    /// handoff settle slot (if any) and publish a failure through the result
    /// sink resolved from the shared ability manager.
    async fn notify_background_completion_failure(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
        error_message: &str,
    ) {
        self.execute_pipeline
            .notify_background_completion_failure(task_id, session, error_message)
            .await;
    }

    // ---- 2b: live schedule loop + execute path + start/stop/pause/cancel ----

    /// Whether the live loop is running — mirrors Java `running`.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Mirrors Java `start()`: marks running + spawns a tokio task that runs
    /// [`Self::schedule_loop`] every `schedule_interval` seconds. Takes
    /// `Arc<Self>` so the loop can clone the Arc into per-task spawns (the
    /// execute path methods are `&self`, reached via Arc auto-deref). Returns
    /// immediately; the loop self-exits when [`Self::is_running`] is false.
    pub async fn start(self: Arc<Self>) {
        if self.running.swap(true, Ordering::SeqCst) {
            log::warn!("DuplexTaskScheduler is already running");
            return;
        }
        let interval = self.config.read().await.base.schedule_interval;
        let dur = if interval > 0.0 {
            Duration::from_secs_f64(interval)
        } else {
            Duration::from_millis(100)
        };
        let this = self;
        tokio::spawn(async move {
            loop {
                if !this.is_running() {
                    break;
                }
                this.clone().schedule_loop().await;
                tokio::time::sleep(dur).await;
            }
        });
        log::info!("DuplexTaskScheduler started");
    }

    /// Mirrors Java `stop()`: marks not-running, aborts every running task
    /// handle (java interrupts threads), awaits them up to 5s each, then
    /// clears `runningTasks`. The loop task exits on its next flag check.
    pub async fn stop(&self) {
        if !self.running.swap(false, Ordering::SeqCst) {
            log::warn!("DuplexTaskScheduler is not running");
            return;
        }
        // Take + abort all running task handles.
        let handles: Vec<(String, JoinHandle<()>)> = {
            let mut rt = self.running_tasks.lock().await;
            rt.iter_mut()
                .filter_map(|(id, e)| e.handle.take().map(|h| (id.clone(), h)))
                .collect()
        };
        for (id, h) in &handles {
            h.abort();
            log::info!("Cancelled task {}", id);
        }
        for (id, h) in handles {
            match tokio::time::timeout(Duration::from_secs(5), h).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => log::warn!("Task {} ended with: {}", id, e),
                Err(_) => log::warn!("Task {} did not finish within 5s of abort", id),
            }
        }
        self.running_tasks.lock().await.clear();
        log::info!("DuplexTaskScheduler stopped");
    }

    /// Mirrors Java `scheduleLoop()`: drain SUBMITTED tasks, and for each
    /// (under the `runningTasks` lock) enforce the global concurrency limit
    /// (break), skip already-running (continue), enforce the per-session slot
    /// when parallel session queries are disabled (continue), then spawn
    /// [`Self::execute_task_wrapper`] on a tokio task + record the handle.
    async fn schedule_loop(self: Arc<Self>) {
        if !self.is_running() {
            return;
        }
        // Read config flags + limit up front (avoid awaiting under the lock).
        let max_concurrent = self.config.read().await.base.max_concurrent_tasks;
        let parallel = self.is_parallel_session_queries_enabled().await;
        let submitted = match self
            .task_manager
            .get_task(&TaskFilter::by_status(TaskStatus::Submitted))
            .await
        {
            Ok(t) => t,
            Err(e) => {
                log::error!("DuplexTaskScheduler schedule loop error: {}", e);
                return;
            }
        };
        for task in submitted {
            let session = match self.resolve_session_for_task(&task).await {
                Some(s) => s,
                None => {
                    log::warn!(
                        "Task {} session {} not found, skipping",
                        task.task_id,
                        task.session_id
                    );
                    continue;
                }
            };
            let task_id = task.task_id.clone();
            let session_id = task.session_id.clone();
            let task_type = task.task_type.clone();
            let mut break_outer = false;
            {
                let mut rt = self.running_tasks.lock().await;
                if max_concurrent > 0 && (rt.len() as u32) >= max_concurrent {
                    log::warn!(
                        "Reached max concurrent tasks limit ({}), waiting for next schedule",
                        max_concurrent
                    );
                    break_outer = true;
                } else if rt.contains_key(&task_id) {
                    // already running
                } else if !parallel && rt.values().any(|e| e.session_id == session_id) {
                    log::warn!(
                        "Session {} already has a running task, task {} waits (allowParallelSessionQueries=false)",
                        session_id,
                        task_id
                    );
                } else {
                    let s = Arc::clone(&self);
                    let tid = task_id.clone();
                    let sess = Arc::clone(&session);
                    let handle = tokio::spawn(async move {
                        s.execute_task_wrapper(&tid, sess).await;
                    });
                    rt.insert(
                        task_id.clone(),
                        RunningTaskEntry {
                            session_id: session_id.clone(),
                            executor: None,
                            handle: Some(handle),
                        },
                    );
                    log::info!("Task {} ({}) started", task_id, task_type);
                }
            }
            if break_outer {
                break;
            }
        }
    }

    /// Mirrors Java `executeTaskWrapper(taskId, session)`: runs the execute
    /// pipeline (timeout wrapper + finally cleanup, see
    /// [`TaskExecutePipeline::execute_wrapper`]). Returns `()` — the scheduled
    /// spawn ignores the pipeline result like Java's thread did.
    async fn execute_task_wrapper(&self, task_id: &str, session: Arc<TaskScopedAgentSessionApi>) {
        self.execute_pipeline.execute_wrapper(task_id, session).await;
    }

    /// Mirrors Java `pauseTask(taskId)`: resolve task + session, fetch the
    /// running entry's executor, negotiate `canPause`/`pause`, abort the
    /// task handle (java interrupts the thread), mark PAUSED.
    pub async fn pause_task(&self, task_id: &str) -> bool {
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        let task = match tasks.into_iter().next() {
            Some(t) => t,
            None => {
                log::error!("Task {} not found in TaskManager", task_id);
                return false;
            }
        };
        let session = match self.session_registry.get_session(&task.session_id).await {
            Some(s) => s,
            None => {
                log::error!("Session {} not found for task {}", task.session_id, task_id);
                return false;
            }
        };
        // Java gates on the running ENTRY (`entry == null` → false); an entry
        // with a not-yet-bound executor still proceeds to the interrupt step
        // (the executor negotiation is simply skipped).
        let executor = {
            let rt = self.running_tasks.lock().await;
            match rt.get(task_id) {
                Some(e) => e.executor.clone(),
                None => {
                    log::warn!("Task {} is not running, cannot pause", task_id);
                    return false;
                }
            }
        };
        if let Some(executor) = executor {
            let check = executor.can_pause(task_id, session.session_id()).await;
            if !check.can_pause {
                log::warn!(
                    "Task {} cannot be paused, reason: {}",
                    task_id,
                    check.reason
                );
                return false;
            }
            executor.pause(task_id, session.session_id()).await;
        }
        {
            let mut rt = self.running_tasks.lock().await;
            match rt.get_mut(task_id) {
                Some(entry) => {
                    if let Some(h) = &entry.handle {
                        h.abort();
                    }
                }
                None => {
                    log::warn!(
                        "Task {} was already removed during pause operation",
                        task_id
                    );
                    return false;
                }
            }
        }
        self.task_manager
            .update_task_status(task_id, TaskStatus::Paused, None)
            .await;
        log::info!("Task {} paused successfully", task_id);
        true
    }

    /// Mirrors Java `cancelTask(taskId)`: resolve task + session, fetch the
    /// running entry's executor, negotiate `canCancel`/`cancel`, abort the
    /// task handle, mark CANCELED, mark the UA turn skipped.
    pub async fn cancel_task(&self, task_id: &str) -> bool {
        if self
            .session_bridge
            .get()
            .is_some_and(|bridge| bridge.cancel(task_id, "task cancelled"))
        {
            return true;
        }
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        let task = match tasks.into_iter().next() {
            Some(t) => t,
            None => {
                log::error!("Task {} not found in TaskManager", task_id);
                return false;
            }
        };
        let session = match self.session_registry.get_session(&task.session_id).await {
            Some(s) => s,
            None => {
                log::error!("Session {} not found for task {}", task.session_id, task_id);
                return false;
            }
        };
        // Java gates on the running ENTRY (`entry == null` → false); an entry
        // with a not-yet-bound executor still proceeds to the interrupt step.
        let executor = {
            let rt = self.running_tasks.lock().await;
            match rt.get(task_id) {
                Some(e) => e.executor.clone(),
                None => {
                    log::warn!("Task {} is not running, cannot cancel", task_id);
                    return false;
                }
            }
        };
        if let Some(executor) = executor {
            let check = executor.can_cancel(task_id, session.session_id()).await;
            if !check.can_cancel {
                log::warn!("Task {} cannot be cancelled: {}", task_id, check.reason);
                return false;
            }
            executor.cancel(task_id, session.session_id()).await;
        }
        {
            let mut rt = self.running_tasks.lock().await;
            match rt.get_mut(task_id) {
                Some(entry) => {
                    if let Some(h) = &entry.handle {
                        h.abort();
                    }
                }
                None => {
                    log::warn!(
                        "Task {} was already removed during cancel operation",
                        task_id
                    );
                    return false;
                }
            }
        }
        self.task_manager
            .update_task_status(task_id, TaskStatus::Canceled, None)
            .await;
        self.mark_ua_turn_skipped_if_needed(&task).await;
        log::info!("Task {} cancelled successfully", task_id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::context_engine_config::ContextEngineConfig;
    use crate::controller::config::ControllerConfig;
    use crate::controller::modules::{EventHandler, EventHandlerInput};
    use crate::controller::schema::controller_output::ControllerOutputPayload;
    use crate::controller::schema::data_frame::DataFrame;
    use crate::duplexagent::schema::deferred_a2a_handoff_settle;
    use async_trait::async_trait;
    use serde_json::json;
    use std::sync::atomic::AtomicUsize;

    /// Counting handler that records the type of each task event dispatched.
    struct CountingHandler {
        completions: Arc<AtomicUsize>,
        interactions: Arc<AtomicUsize>,
        failures: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl EventHandler for CountingHandler {
        async fn handle_input(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
            None
        }
        async fn handle_task_interaction(
            &self,
            _input: EventHandlerInput,
        ) -> Option<serde_json::Value> {
            self.interactions.fetch_add(1, Ordering::SeqCst);
            None
        }
        async fn handle_task_completion(
            &self,
            _input: EventHandlerInput,
        ) -> Option<serde_json::Value> {
            self.completions.fetch_add(1, Ordering::SeqCst);
            None
        }
        async fn handle_task_failed(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
            self.failures.fetch_add(1, Ordering::SeqCst);
            None
        }
        async fn handle_follow_up(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
            None
        }
    }

    fn make_card() -> AgentCard {
        AgentCard::new("duplex-test-agent", "Duplex Test", "test")
    }

    fn make_config(parallel: bool, max_concurrent: u32) -> DuplexControllerConfig {
        let mut base = ControllerConfig::default();
        base.max_concurrent_tasks = max_concurrent;
        let mut cfg = DuplexControllerConfig::new(base);
        cfg.allow_parallel_session_queries = parallel;
        cfg
    }

    async fn make_scheduler(parallel: bool, max_concurrent: u32) -> DuplexTaskScheduler {
        let cfg = make_config(parallel, max_concurrent);
        let tm = Arc::new(AsyncTaskManager::new(cfg.base.clone()));
        let eq = Arc::new(ParallelEventQueue::new(cfg.base.clone()));
        let context_engine = Arc::new(Mutex::new(ContextEngine::new(
            ContextEngineConfig::default(),
        )));
        DuplexTaskScheduler::new(
            cfg,
            tm,
            eq,
            make_card(),
            Arc::new(DuplexAbilityManager::new()),
            context_engine,
        )
    }

    fn cockpit(session_id: &str) -> Arc<TaskScopedAgentSessionApi> {
        let api = AgentSessionApi::with_id(Some(session_id));
        Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(api)))
    }

    #[tokio::test]
    async fn ctor_and_accessors() {
        let s = make_scheduler(false, 3).await;
        assert_eq!(s.card().id(), "duplex-test-agent");
        assert!(!s.is_running());
        let cfg = s.get_config().await;
        assert_eq!(cfg.base.max_concurrent_tasks, 3);
        assert!(!cfg.allow_parallel_session_queries);
    }

    #[tokio::test]
    async fn set_config_updates_flags() {
        let s = make_scheduler(false, 1).await;
        s.set_config(make_config(true, 7)).await;
        let cfg = s.get_config().await;
        assert!(cfg.allow_parallel_session_queries);
        assert_eq!(cfg.base.max_concurrent_tasks, 7);
    }

    #[tokio::test]
    async fn session_registration_and_resolve() {
        let s = make_scheduler(false, 1).await;
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        assert_eq!(s.get_sessions().await, vec!["sess-1".to_string()]);

        let task = Task::new("sess-1", "task-A", "react");
        // taskSessions miss -> falls back to sessions[sessionId].
        let resolved = s.resolve_session_for_task(&task).await.unwrap();
        assert_eq!(resolved.session_id(), "sess-1");

        // taskSessions hit takes precedence.
        let cp_task = cockpit("sess-2");
        s.register_task_session("task-A", Arc::clone(&cp_task))
            .await;
        let resolved2 = s.resolve_session_for_task(&task).await.unwrap();
        assert_eq!(resolved2.session_id(), "sess-2");

        s.unregister_task_session("task-A").await;
        let resolved3 = s.resolve_session_for_task(&task).await.unwrap();
        assert_eq!(resolved3.session_id(), "sess-1");

        s.remove_session("sess-1").await;
        assert!(s.get_sessions().await.is_empty());
    }

    #[tokio::test]
    async fn executor_registry_roundtrip() {
        use crate::controller::schema::controller_output::ControllerOutputChunk;
        use crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor;

        struct Echo;
        #[async_trait]
        impl DuplexTaskExecutor for Echo {
            async fn execute_ability(
                &self,
                _task_id: &str,
                _session: Arc<TaskScopedAgentSessionApi>,
            ) -> Result<Vec<ControllerOutputChunk>, String> {
                Ok(vec![])
            }
        }
        let s = make_scheduler(false, 1).await;
        assert!(!s.executor_registry().has_executor("react").await);
        s.register_executor("react", Arc::new(Echo)).await;
        assert!(s.executor_registry().has_executor("react").await);
        assert!(s
            .get_task_executor_registry()
            .get_executor("react")
            .await
            .is_some());
    }

    #[tokio::test]
    async fn is_background_checkpoint_round_predicates() {
        let mut bg = Task::new("s", "t1", "react");
        bg.metadata = Some(json!({ "background_delegation_complete": true }));
        assert!(DuplexTaskScheduler::is_background_checkpoint_round(&bg));

        let mut remote = Task::new("s", "t2", "react");
        remote.metadata = Some(json!({ "remote_delegation_progress": true }));
        assert!(DuplexTaskScheduler::is_background_checkpoint_round(&remote));

        let mut mcp = Task::new("s", "t3", "react");
        mcp.metadata = Some(json!({ "mcp_async_task_progress": true }));
        assert!(DuplexTaskScheduler::is_background_checkpoint_round(&mcp));

        let plain = Task::new("s", "t4", "react");
        assert!(!DuplexTaskScheduler::is_background_checkpoint_round(&plain));
    }

    #[tokio::test]
    async fn are_all_tasks_completed() {
        let s = make_scheduler(false, 5).await;
        // Empty -> true.
        assert!(s.are_all_tasks_completed("sess-x").await);

        let mut t1 = Task::new("sess-x", "t1", "react");
        t1.status = TaskStatus::Submitted;
        s.task_manager().add_task(t1).await.unwrap();
        assert!(!s.are_all_tasks_completed("sess-x").await);

        let mut t2 = Task::new("sess-x", "t2", "react");
        t2.status = TaskStatus::Completed;
        s.task_manager().add_task(t2).await.unwrap();
        // t1 still Submitted -> false.
        assert!(!s.are_all_tasks_completed("sess-x").await);

        s.task_manager()
            .update_task_status("t1", TaskStatus::Completed, None)
            .await;
        assert!(s.are_all_tasks_completed("sess-x").await);
    }

    #[tokio::test]
    async fn concurrency_helpers_reflect_running_tasks() {
        let s = make_scheduler(false, 2).await;
        assert!(!s.is_global_concurrency_limit_reached().await);
        assert!(!s.has_running_task_for_session("sess-1").await);
        assert!(!s.must_wait_for_session_slot("sess-1").await);

        // Simulate two running tasks (2b will spawn real handles).
        {
            let mut rt = s.running_tasks.lock().await;
            rt.insert("t1".to_string(), RunningTaskEntry::new("sess-1"));
            rt.insert("t2".to_string(), RunningTaskEntry::new("sess-2"));
        }
        // limit=2, size=2 -> reached.
        assert!(s.is_global_concurrency_limit_reached().await);
        assert!(s.has_running_task_for_session("sess-1").await);
        // non-parallel + has running task -> must wait.
        assert!(s.must_wait_for_session_slot("sess-1").await);

        // Parallel mode disables the session-slot wait.
        s.set_config(make_config(true, 2)).await;
        assert!(!s.must_wait_for_session_slot("sess-1").await);
    }

    #[tokio::test]
    async fn has_active_foreground_work_with_submitted_session_task() {
        let s = make_scheduler(false, 5).await;
        let mut t = Task::new("sess-1", "t-fg", "react");
        t.status = TaskStatus::Submitted;
        s.task_manager().add_task(t).await.unwrap();
        assert!(s.has_active_foreground_work("sess-1", None).await);
        // Excluding the only task -> idle.
        assert!(!s.has_active_foreground_work("sess-1", Some("t-fg")).await);

        // A background-checkpoint task does not count as foreground.
        let mut bg = Task::new("sess-1", "t-bg", "react");
        bg.status = TaskStatus::Submitted;
        bg.metadata = Some(json!({ "background_delegation_complete": true }));
        s.task_manager().add_task(bg).await.unwrap();
        assert!(!s.has_active_foreground_work("sess-1", Some("t-fg")).await);
    }

    #[tokio::test]
    async fn mark_ua_turn_skipped_when_atomicity_enabled() {
        let s = make_scheduler(false, 5).await;
        let gate = Arc::new(SessionUaGate::new());
        s.set_session_ua_gate(Some(Arc::clone(&gate))).await;

        // UA atomicity disabled by default -> no-op even with a gate.
        let plain = Task::new("sess-1", "t1", "react");
        s.mark_ua_turn_skipped_if_needed(&plain).await;

        s.set_config({
            let mut cfg = make_config(false, 5);
            cfg.enable_session_ua_atomicity = true;
            cfg
        })
        .await;

        // Task without a ua_turn_seq metadata -> resolve returns -1 -> no-op.
        s.mark_ua_turn_skipped_if_needed(&plain).await;

        // With a ua_turn_seq, mark_skipped records the turn (no panic).
        let mut seq_task = Task::new("sess-1", "t2", "react");
        seq_task.metadata = Some(json!({ "ua_turn_seq": 3 }));
        s.mark_ua_turn_skipped_if_needed(&seq_task).await;
        // No observable assertion beyond not panicking; the gate silently
        // no-ops for an unregistered session (mirrors Java).
    }

    #[tokio::test]
    async fn write_task_stream_non_parallel_writes_to_session() {
        let s = make_scheduler(false, 5).await;
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::task_completion(vec![DataFrame::text("hi")]),
        );
        let r = s.write_task_stream(&cp, "t1", &chunk).await;
        assert!(r.is_ok());
    }

    #[tokio::test]
    async fn publish_task_event_dispatches_completion() {
        let s = make_scheduler(false, 5).await;
        let completions = Arc::new(AtomicUsize::new(0));
        let handler = Arc::new(CountingHandler {
            completions: Arc::clone(&completions),
            interactions: Arc::new(AtomicUsize::new(0)),
            failures: Arc::new(AtomicUsize::new(0)),
        });
        s.event_queue().set_event_handler(handler).await;
        s.event_queue()
            .subscribe(s.card().id(), "sess-1")
            .await
            .unwrap();

        let cp = cockpit("sess-1");
        s.task_manager()
            .add_task(Task::new("sess-1", "t1", "react"))
            .await
            .unwrap();

        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::task_completion(vec![DataFrame::text("done")]),
        )
        .with_last_chunk();
        s.publish_task_event("t1", &cp, &chunk).await;
        assert_eq!(completions.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn publish_task_event_failed_sets_task_error() {
        let s = make_scheduler(false, 5).await;
        let failures = Arc::new(AtomicUsize::new(0));
        let handler = Arc::new(CountingHandler {
            completions: Arc::new(AtomicUsize::new(0)),
            interactions: Arc::new(AtomicUsize::new(0)),
            failures: Arc::clone(&failures),
        });
        s.event_queue().set_event_handler(handler).await;
        s.event_queue()
            .subscribe(s.card().id(), "sess-1")
            .await
            .unwrap();

        let cp = cockpit("sess-1");
        s.task_manager()
            .add_task(Task::new("sess-1", "t1", "react"))
            .await
            .unwrap();

        let chunk = ControllerOutputChunk::new(0, ControllerOutputPayload::task_failed("boom"))
            .with_last_chunk();
        s.publish_task_event("t1", &cp, &chunk).await;
        assert_eq!(failures.load(Ordering::SeqCst), 1);

        let tasks = s
            .task_manager()
            .get_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        assert_eq!(tasks[0].error_message.as_deref(), Some("boom"));
    }

    #[tokio::test]
    async fn handle_task_execution_failure_marks_failed_and_publishes() {
        let s = make_scheduler(false, 5).await;
        let failures = Arc::new(AtomicUsize::new(0));
        let handler = Arc::new(CountingHandler {
            completions: Arc::new(AtomicUsize::new(0)),
            interactions: Arc::new(AtomicUsize::new(0)),
            failures: Arc::clone(&failures),
        });
        s.event_queue().set_event_handler(handler).await;
        s.event_queue()
            .subscribe(s.card().id(), "sess-1")
            .await
            .unwrap();

        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        s.task_manager()
            .add_task(Task::new("sess-1", "t1", "react"))
            .await
            .unwrap();

        s.handle_task_execution_failure("t1", &cp, "execution exploded")
            .await;
        assert_eq!(failures.load(Ordering::SeqCst), 1);
        let tasks = s
            .task_manager()
            .get_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        assert_eq!(tasks[0].status, TaskStatus::Failed);
        assert_eq!(
            tasks[0].error_message.as_deref(),
            Some("execution exploded")
        );
    }

    #[tokio::test]
    #[serial_test::serial(duplex_handoff_globals)]
    async fn notify_background_completion_fails_deferred_a2a_settle() {
        let s = make_scheduler(false, 5).await;
        let cp = cockpit("sess-1");

        let a2a_id = format!("a2a-notify-{}", line!());
        let _rx = deferred_a2a_handoff_settle::register(&a2a_id);

        let mut bg = Task::new("sess-1", "t-bg", "react");
        bg.metadata = Some(json!({
            "background_delegation_complete": true,
            "background_delegation_a2a_task_id": a2a_id,
        }));
        s.task_manager().add_task(bg).await.unwrap();

        s.notify_background_completion_failure("t-bg", &cp, "bg failed")
            .await;
        // The receiver should now carry the synthetic failure payload.
        let rx = deferred_a2a_handoff_settle::register(&a2a_id);
        let borrowed = rx.borrow();
        assert!(borrowed.is_some(), "a2a settle slot should be resolved");
        assert_eq!(borrowed.as_ref().unwrap()["error"], json!(true));
    }

    #[tokio::test]
    async fn background_pin_release_when_idle() {
        let s = make_scheduler(false, 5).await;
        let releases = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&releases);
        let releaser: Arc<dyn Fn(&TaskScopedAgentSessionApi) + Send + Sync> =
            Arc::new(move |_s: &TaskScopedAgentSessionApi| {
                count.fetch_add(1, Ordering::SeqCst);
            });
        s.set_background_completion_pin_releaser(Some(releaser))
            .await;

        let cp = cockpit("sess-1");
        let mut bg = Task::new("sess-1", "t-bg", "react");
        bg.metadata = Some(json!({ "background_delegation_complete": true }));
        s.task_manager().add_task(bg).await.unwrap();

        // No foreground work -> immediate release.
        s.release_background_completion_pin_if_needed("t-bg", &cp)
            .await;
        assert_eq!(releases.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn background_pin_deferred_then_flushed() {
        let s = make_scheduler(false, 5).await;
        let releases = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&releases);
        let releaser: Arc<dyn Fn(&TaskScopedAgentSessionApi) + Send + Sync> =
            Arc::new(move |_s: &TaskScopedAgentSessionApi| {
                count.fetch_add(1, Ordering::SeqCst);
            });
        s.set_background_completion_pin_releaser(Some(releaser))
            .await;

        let cp = cockpit("sess-1");
        let mut bg = Task::new("sess-1", "t-bg", "react");
        bg.metadata = Some(json!({ "background_delegation_complete": true }));
        s.task_manager().add_task(bg).await.unwrap();

        // Plant an active foreground task so the release is deferred.
        let mut fg = Task::new("sess-1", "t-fg", "react");
        fg.status = TaskStatus::Submitted;
        s.task_manager().add_task(fg).await.unwrap();

        s.release_background_completion_pin_if_needed("t-bg", &cp)
            .await;
        assert_eq!(
            releases.load(Ordering::SeqCst),
            0,
            "should defer while foreground work active"
        );
        // A deferred count was recorded.
        let pending = s.deferred_count("sess-1").await;
        assert_eq!(pending, 1);

        // Complete the foreground task -> flush releases the deferred pin.
        s.task_manager()
            .update_task_status("t-fg", TaskStatus::Completed, None)
            .await;
        // Trigger a flush via a non-background finishing task (mirrors Java
        // flushDeferredBackgroundCompletionPinsIfIdle path).
        let mut other = Task::new("sess-1", "t-other", "react");
        other.status = TaskStatus::Completed;
        s.task_manager().add_task(other).await.unwrap();
        s.release_background_completion_pin_if_needed("t-other", &cp)
            .await;
        assert_eq!(
            releases.load(Ordering::SeqCst),
            1,
            "deferred pin should be flushed once idle"
        );
    }

    #[tokio::test]
    async fn ensure_session_completion_signal_writes_when_all_done() {
        let s = make_scheduler(false, 5).await;
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;

        let mut t = Task::new("sess-1", "t1", "react");
        t.status = TaskStatus::Completed;
        s.task_manager().add_task(t).await.unwrap();

        // All completed + non-parallel -> writes completion chunk (no panic,
        // write succeeds).
        s.ensure_session_completion_signal("sess-1").await;

        // Parallel mode -> no-op (no write).
        s.set_config(make_config(true, 5)).await;
        s.ensure_session_completion_signal("sess-1").await;
    }

    // ---- 2b: live loop + execute path + pause/cancel ----

    use crate::controller::modules::task_executor::{CancelCheckResult, PauseCheckResult};

    /// Mock executor returning preset chunks (or an error).
    struct MockExecutor {
        chunks: Vec<ControllerOutputChunk>,
        error: Option<String>,
    }

    #[async_trait]
    impl DuplexTaskExecutor for MockExecutor {
        async fn execute_ability(
            &self,
            _task_id: &str,
            _session: Arc<TaskScopedAgentSessionApi>,
        ) -> Result<Vec<ControllerOutputChunk>, String> {
            match &self.error {
                Some(e) => Err(e.clone()),
                None => Ok(self.chunks.clone()),
            }
        }
    }

    /// Executor that permits pause/cancel (overrides the no-op defaults).
    struct PausableExecutor;

    #[async_trait]
    impl DuplexTaskExecutor for PausableExecutor {
        async fn execute_ability(
            &self,
            _task_id: &str,
            _session: Arc<TaskScopedAgentSessionApi>,
        ) -> Result<Vec<ControllerOutputChunk>, String> {
            Ok(vec![])
        }
        async fn can_pause(&self, _task_id: &str, _session_id: &str) -> PauseCheckResult {
            PauseCheckResult::new(true, "ok")
        }
        async fn pause(&self, _task_id: &str, _session_id: &str) -> bool {
            true
        }
        async fn can_cancel(&self, _task_id: &str, _session_id: &str) -> CancelCheckResult {
            CancelCheckResult::new(true, "ok")
        }
        async fn cancel(&self, _task_id: &str, _session_id: &str) -> bool {
            true
        }
    }

    fn completion_chunk() -> ControllerOutputChunk {
        ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::task_completion(vec![DataFrame::text("done")]),
        )
        .with_last_chunk()
    }

    #[tokio::test]
    async fn execute_task_wrapper_completes_task() {
        let s = make_scheduler(false, 5).await;
        let completions = Arc::new(AtomicUsize::new(0));
        let handler = Arc::new(CountingHandler {
            completions: Arc::clone(&completions),
            interactions: Arc::new(AtomicUsize::new(0)),
            failures: Arc::new(AtomicUsize::new(0)),
        });
        s.event_queue().set_event_handler(handler).await;
        s.event_queue()
            .subscribe(s.card().id(), "sess-1")
            .await
            .unwrap();
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        s.register_executor(
            "react",
            Arc::new(MockExecutor {
                chunks: vec![completion_chunk()],
                error: None,
            }),
        )
        .await;
        let mut task = Task::new("sess-1", "t1", "react");
        task.status = TaskStatus::Submitted;
        s.task_manager().add_task(task).await.unwrap();
        // Pre-insert a running entry (mirrors schedule_loop) so the executor
        // can be stamped + the finally cleanup removes it.
        {
            let mut rt = s.running_tasks.lock().await;
            rt.insert("t1".to_string(), RunningTaskEntry::new("sess-1"));
        }
        s.execute_task_wrapper("t1", Arc::clone(&cp)).await;
        let tasks = s
            .task_manager()
            .get_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        assert_eq!(tasks[0].status, TaskStatus::Completed);
        assert_eq!(completions.load(Ordering::SeqCst), 1);
        // finally cleanup removed the running entry.
        assert!(s.running_tasks.lock().await.is_empty());
    }

    #[tokio::test]
    async fn execute_task_wrapper_handles_executor_error() {
        let s = make_scheduler(false, 5).await;
        let failures = Arc::new(AtomicUsize::new(0));
        let handler = Arc::new(CountingHandler {
            completions: Arc::new(AtomicUsize::new(0)),
            interactions: Arc::new(AtomicUsize::new(0)),
            failures: Arc::clone(&failures),
        });
        s.event_queue().set_event_handler(handler).await;
        s.event_queue()
            .subscribe(s.card().id(), "sess-1")
            .await
            .unwrap();
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        s.register_executor(
            "react",
            Arc::new(MockExecutor {
                chunks: vec![],
                error: Some("executor blew up".to_string()),
            }),
        )
        .await;
        let mut task = Task::new("sess-1", "t1", "react");
        task.status = TaskStatus::Submitted;
        s.task_manager().add_task(task).await.unwrap();
        {
            let mut rt = s.running_tasks.lock().await;
            rt.insert("t1".to_string(), RunningTaskEntry::new("sess-1"));
        }
        s.execute_task_wrapper("t1", Arc::clone(&cp)).await;
        // executeAbility error -> handle_task_execution_failure -> FAILED + published.
        let tasks = s
            .task_manager()
            .get_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        assert_eq!(tasks[0].status, TaskStatus::Failed);
        assert_eq!(failures.load(Ordering::SeqCst), 1);
        assert!(s.running_tasks.lock().await.is_empty());
    }

    #[tokio::test]
    async fn execute_task_wrapper_missing_executor_fails_task() {
        let s = make_scheduler(false, 5).await;
        let failures = Arc::new(AtomicUsize::new(0));
        let handler = Arc::new(CountingHandler {
            completions: Arc::new(AtomicUsize::new(0)),
            interactions: Arc::new(AtomicUsize::new(0)),
            failures: Arc::clone(&failures),
        });
        s.event_queue().set_event_handler(handler).await;
        s.event_queue()
            .subscribe(s.card().id(), "sess-1")
            .await
            .unwrap();
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        // No executor registered for "react".
        let mut task = Task::new("sess-1", "t1", "react");
        task.status = TaskStatus::Submitted;
        s.task_manager().add_task(task).await.unwrap();
        {
            let mut rt = s.running_tasks.lock().await;
            rt.insert("t1".to_string(), RunningTaskEntry::new("sess-1"));
        }
        s.execute_task_wrapper("t1", Arc::clone(&cp)).await;
        let tasks = s
            .task_manager()
            .get_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        assert_eq!(tasks[0].status, TaskStatus::Failed);
        assert_eq!(failures.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn start_picks_up_submitted_task_and_completes() {
        let s = Arc::new(make_scheduler(false, 5).await);
        // Short schedule interval for a fast test.
        {
            let mut cfg = make_config(false, 5);
            cfg.base.schedule_interval = 0.05;
            s.set_config(cfg).await;
        }
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        s.register_executor(
            "react",
            Arc::new(MockExecutor {
                chunks: vec![completion_chunk()],
                error: None,
            }),
        )
        .await;
        let mut task = Task::new("sess-1", "t1", "react");
        task.status = TaskStatus::Submitted;
        s.task_manager().add_task(task).await.unwrap();

        Arc::clone(&s).start().await;
        // Poll for completion (loop runs every 50ms).
        let mut completed = false;
        for _ in 0..50 {
            let tasks = s
                .task_manager()
                .get_task(&TaskFilter::by_task_id("t1"))
                .await
                .unwrap();
            if tasks[0].status == TaskStatus::Completed {
                completed = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        s.stop().await;
        assert!(completed, "task should have been picked up + completed");
        assert!(!s.is_running());
    }

    #[tokio::test]
    async fn start_stop_lifecycle_no_tasks() {
        let s = Arc::new(make_scheduler(false, 5).await);
        {
            let mut cfg = make_config(false, 5);
            cfg.base.schedule_interval = 0.05;
            s.set_config(cfg).await;
        }
        assert!(!s.is_running());
        Arc::clone(&s).start().await;
        assert!(s.is_running());
        // Let the loop tick once with no tasks.
        tokio::time::sleep(Duration::from_millis(80)).await;
        s.stop().await;
        assert!(!s.is_running());
        assert!(s.running_tasks.lock().await.is_empty());
    }

    #[tokio::test]
    async fn pause_cancel_not_running_returns_false() {
        let s = make_scheduler(false, 5).await;
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        s.task_manager()
            .add_task(Task::new("sess-1", "t1", "react"))
            .await
            .unwrap();
        // No running entry -> both return false.
        assert!(!s.pause_task("t1").await);
        assert!(!s.cancel_task("t1").await);
    }

    #[tokio::test]
    async fn pause_cancel_unknown_task_returns_false() {
        let s = make_scheduler(false, 5).await;
        assert!(!s.pause_task("nope").await);
        assert!(!s.cancel_task("nope").await);
    }

    #[tokio::test]
    async fn cancel_task_with_running_entry() {
        let s = make_scheduler(false, 5).await;
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        s.task_manager()
            .add_task(Task::new("sess-1", "t1", "react"))
            .await
            .unwrap();
        // Plant a running entry with a cancelable executor + a dummy handle.
        let handle = tokio::spawn(async {});
        {
            let mut rt = s.running_tasks.lock().await;
            rt.insert(
                "t1".to_string(),
                RunningTaskEntry {
                    session_id: "sess-1".to_string(),
                    executor: Some(Arc::new(PausableExecutor)),
                    handle: Some(handle),
                },
            );
        }
        assert!(s.cancel_task("t1").await);
        let tasks = s
            .task_manager()
            .get_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        assert_eq!(tasks[0].status, TaskStatus::Canceled);
    }

    #[tokio::test]
    async fn pause_task_with_running_entry() {
        let s = make_scheduler(false, 5).await;
        let cp = cockpit("sess-1");
        s.register_session("sess-1", Arc::clone(&cp)).await;
        s.task_manager()
            .add_task(Task::new("sess-1", "t1", "react"))
            .await
            .unwrap();
        let handle = tokio::spawn(async {});
        {
            let mut rt = s.running_tasks.lock().await;
            rt.insert(
                "t1".to_string(),
                RunningTaskEntry {
                    session_id: "sess-1".to_string(),
                    executor: Some(Arc::new(PausableExecutor)),
                    handle: Some(handle),
                },
            );
        }
        assert!(s.pause_task("t1").await);
        let tasks = s
            .task_manager()
            .get_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        assert_eq!(tasks[0].status, TaskStatus::Paused);
    }
}
