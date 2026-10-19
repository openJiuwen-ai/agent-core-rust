//! Mirrors Java `com.openjiuwen.core.controller.ControllerAccess`.
//!
//! Java's `ControllerAccess` is a reflection utility: the duplexagent overlay
//! reads/writes the *package-private* fields of the base `Controller`
//! (`card`/`config`/`taskManager`/`eventQueue`/`taskScheduler`/
//! `eventHandler`/`started`) from a different package via `setAccessible`.
//!
//! Rust has no reflection, so Java's reflective helpers collapse to ordinary
//! accessor calls. To keep the `core/controller` package layout mirroring the
//! Java one, the base `Controller`'s field accessors are gathered in an
//! `impl Controller` block here (the fields are `pub(crate)` — sibling-module
//! visible, the Rust analogue of Java package-private). Callers keep using
//! `controller.card()` / `controller.event_handler()` etc. unchanged.
//!
//! Field visibility note: `Controller` in `base.rs` declares its fields
//! `pub(crate)` specifically so this module can reach them the way Java
//! reaches package-private fields.

use std::sync::Arc;
use tokio::sync::Mutex;

use crate::context::context_engine::ContextEngine;
use crate::controller::base::Controller;
use crate::session::session::Session;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_handler::EventHandler;
use crate::controller::modules::event_queue::EventQueue;
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::modules::task_scheduler::TaskScheduler;
use crate::single_agent::ability::BaseAbilityManager;
use crate::single_agent::agent_card::AgentCard;

impl Controller {
    /// Mirrors Java `ControllerAccess.initParallelComponents(...)`: backfills
    /// the controller's card / config / ability manager / context engine /
    /// task-manager trio / scheduler in one shot and resets `started`.
    ///
    /// Java sets these fields via reflection from the duplexagent overlay; rust
    /// calls this directly (same-crate, `pub(crate)` fields).
    pub fn init_parallel_components(
        &mut self,
        card: AgentCard,
        config: ControllerConfig,
        ability_manager: BaseAbilityManager,
        context_engine: ContextEngine,
        task_manager: Arc<AsyncTaskManager>,
        event_queue: Arc<EventQueue>,
        task_scheduler: Arc<TaskScheduler>,
    ) {
        self.card = card;
        self.config = config;
        self.ability_manager = Arc::new(Mutex::new(ability_manager));
        self.context_engine = Arc::new(Mutex::new(context_engine));
        self.task_manager = task_manager;
        self.event_queue = event_queue;
        self.task_scheduler = task_scheduler;
        self.started = Arc::new(Mutex::new(false));
    }

    /// Mirrors Java `ControllerAccess.card(controller)`.
    pub fn card(&self) -> &AgentCard {
        &self.card
    }

    /// Mirrors Java `ControllerAccess.config(controller)`.
    pub fn config(&self) -> &ControllerConfig {
        &self.config
    }

    /// Mirrors Java `ControllerAccess.abilityManager(controller)`.
    pub fn ability_manager(&self) -> &Arc<Mutex<BaseAbilityManager>> {
        &self.ability_manager
    }

    /// Mirrors Java `ControllerAccess.contextEngine(controller)`.
    pub fn context_engine(&self) -> &Arc<Mutex<ContextEngine>> {
        &self.context_engine
    }

    /// Mirrors Java `ControllerAccess.taskManager(controller)`.
    pub fn task_manager(&self) -> &Arc<AsyncTaskManager> {
        &self.task_manager
    }

    /// Mirrors Java `ControllerAccess.taskScheduler(controller)`.
    pub fn task_scheduler(&self) -> &Arc<TaskScheduler> {
        &self.task_scheduler
    }

    /// Mirrors Java `ControllerAccess.eventQueue(controller)`.
    pub fn event_queue(&self) -> &Arc<EventQueue> {
        &self.event_queue
    }

    /// Mirrors Java `ControllerAccess.eventHandler(controller)`.
    pub fn event_handler(&self) -> &Arc<Mutex<Option<Arc<dyn EventHandler>>>> {
        &self.event_handler
    }

    /// Mirrors Java `ControllerAccess.started(controller)`.
    ///
    /// The `started` field is a tokio `Mutex<bool>` (read/written by
    /// `Controller::start`/`stop`/`ensure_started` on the async path); this
    /// sync getter uses a blocking lock, same as `set_started`.
    pub fn started(&self) -> bool {
        *self.started.blocking_lock()
    }

    /// Mirrors Java `ControllerAccess.setStarted(controller, started)`.
    pub fn set_started(&self, started: bool) {
        *self.started.blocking_lock() = started;
    }

    /// Mirrors Java `ControllerAccess.restoreTaskManagerState(controller, session)`
    /// (reflectively invokes the base Controller's package-private restore; rust
    /// exposes it as an ordinary pub method over the `pub(crate)` base fn).
    pub async fn restore_task_manager_state(&self, session_id: &str, session: &Session) -> bool {
        self.restore_task_manager_state_inner(session_id, session).await
    }

    /// Mirrors Java `ControllerAccess.saveTaskManagerState(controller, session)`.
    /// Java's clear-first-then-set (`updateState(Map.of("controller", null))`
    /// before the real update) cleans stale nested keys under a merging
    /// `updateState`; rust `update_global` replaces the whole `controller`
    /// key in one insert, so a single update is equivalent.
    pub async fn save_task_manager_state(&self, session: &mut Session) {
        self.save_task_manager_state_inner(session).await
    }

    /// Mirrors Java `ControllerAccess.emitCompletionSignalIfIdle(controller,
    /// session)`: query the session tasks; when no SUBMITTED/WORKING task
    /// remains, write the all-tasks-processed completion chunk.
    pub async fn emit_completion_signal_if_idle(&self, session: &Session) {
        use crate::controller::schema::controller_output::{ControllerOutputChunk, ControllerOutputPayload};
        use crate::controller::task::{TaskFilter, TaskStatus};
        let session_id = session.get_session_id().to_string();
        let tasks = self.task_manager.get_task(&TaskFilter::by_session_id(&session_id)).await.unwrap_or_default();
        let has_active = tasks
            .iter()
            .any(|t| t.status == TaskStatus::Submitted || t.status == TaskStatus::Working);
        if has_active {
            return;
        }
        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::all_tasks_processed("All tasks have been successfully processed"),
        )
        .with_last_chunk();
        let _ = session.write_stream(chunk.to_output_schema()).await;
        log::info!(
            "Immediate completion signal sent for idle session {}",
            session_id
        );
    }
}