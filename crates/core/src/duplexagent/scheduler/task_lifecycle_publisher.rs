//! Mirrors Java `TaskLifecyclePublisher` — task lifecycle event publishing,
//! stream writes, and the session-level completion signal.
//!
//! Terminal chunks must be published **before** the stream write so cleanup
//! racing the HTTP drain cannot drop the event (Java comment on the class).

use std::sync::Arc;

use tokio::sync::RwLock;

use crate::common::exception::BaseError;
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::event::{
    ControllerEvent, TaskCompletionEvent, TaskFailedEvent, TaskInteractionEvent,
};
use crate::controller::task::{Task, TaskFilter, TaskStatus};
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_config_support as config_support;
use crate::duplexagent::base::duplex_controller_parallel_support as parallel_support;
use crate::duplexagent::base::ua_turn_seq_support;
use crate::duplexagent::ua::session_ua_gate::SessionUaGate;
use crate::duplexagent::scheduler::parallel_event_queue::ParallelEventQueue;
use crate::duplexagent::scheduler::scheduler_session_registry::SchedulerSessionRegistry;
use crate::session::agent_session::TaskScopedAgentSessionApi;
use crate::single_agent::agent_card::AgentCard;

/// Mirrors Java inner `TaskLifecyclePublisher`.
pub struct TaskLifecyclePublisher {
    config: Arc<RwLock<DuplexControllerConfig>>,
    task_manager: Arc<AsyncTaskManager>,
    event_queue: Arc<ParallelEventQueue>,
    card: AgentCard,
    session_registry: Arc<SchedulerSessionRegistry>,
    /// Shared with the scheduler; set after construction by the controller.
    session_ua_gate: Arc<RwLock<Option<Arc<SessionUaGate>>>>,
}

impl TaskLifecyclePublisher {
    pub fn new(
        config: Arc<RwLock<DuplexControllerConfig>>,
        task_manager: Arc<AsyncTaskManager>,
        event_queue: Arc<ParallelEventQueue>,
        card: AgentCard,
        session_registry: Arc<SchedulerSessionRegistry>,
        session_ua_gate: Arc<RwLock<Option<Arc<SessionUaGate>>>>,
    ) -> Self {
        Self {
            config,
            task_manager,
            event_queue,
            card,
            session_registry,
            session_ua_gate,
        }
    }

    /// Mirrors Java `writeStream(session, taskId, chunk)`: parallel mode routes
    /// through the task-scoped writer; otherwise writes to the session stream
    /// directly.
    pub async fn write_stream(
        &self,
        session: &TaskScopedAgentSessionApi,
        task_id: &str,
        chunk: &ControllerOutputChunk,
    ) -> Result<(), BaseError> {
        if config_support::is_parallel_session_queries_enabled(Some(&*self.config.read().await))
        {
            parallel_support::write_stream_for_task(
                session,
                Some(task_id),
                chunk.to_output_schema(),
            )
        } else {
            session
                .get_inner()
                .write_stream(chunk.to_output_schema())
                .await
        }
    }

    /// Mirrors Java `publishTaskEventSafely(taskId, session, chunk)`: a thin
    /// try/catch wrapper. Rust's `publish` is infallible (errors are logged
    /// internally), so this delegates directly.
    pub async fn publish_task_event_safely(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
        chunk: &ControllerOutputChunk,
    ) {
        self.publish(task_id, session, chunk).await;
        // A round that ends without committing its first A (empty/error
        // answer) must not leave the next UA turn blocked on the gate.
        if !matches!(
            chunk.controller_payload.type_.as_str(),
            "task_completion" | "task_failed" | "task_interaction"
        ) {
            return;
        }
        let gate = self.session_ua_gate.read().await.clone();
        let Some(gate) = gate else {
            return;
        };
        if !config_support::is_session_ua_atomicity_enabled(Some(&*self.config.read().await)) {
            return;
        }
        if let Ok(tasks) = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
        {
            if let Some(task) = tasks.first() {
                let turn_seq = ua_turn_seq_support::resolve_ua_turn_seq_task(task);
                if turn_seq >= 0 {
                    gate.mark_skipped(&task.session_id, turn_seq, "terminal_without_first_a");
                }
            }
        }
    }

    /// Mirrors Java `publishTaskEvent(taskId, session, chunk)`: resolves the
    /// task, builds the matching `ControllerEvent` (completion / interaction /
    /// failed), stamps chunk metadata onto the event, and publishes to the
    /// event queue. Unknown / empty payload types are logged + dropped.
    pub async fn publish(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
        chunk: &ControllerOutputChunk,
    ) {
        let payload_type = chunk.controller_payload.type_.as_str();
        if payload_type.is_empty() {
            log::error!(
                "DuplexTaskScheduler: cannot publish task event with empty type for task {}",
                task_id
            );
            return;
        }
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        let Some(task) = tasks.into_iter().next() else {
            log::error!(
                "DuplexTaskScheduler: task {} not found when publishing event {}",
                task_id,
                payload_type
            );
            return;
        };
        let payload_data = chunk.controller_payload.data.clone();
        let payload_metadata = chunk.controller_payload.metadata.clone();
        let event: ControllerEvent = match payload_type {
            "task_completion" => {
                let mut ev = TaskCompletionEvent::new(payload_data).with_task(task);
                ev.base.metadata = payload_metadata;
                ControllerEvent::TaskCompletion(ev)
            }
            "task_interaction" => {
                let mut ev = TaskInteractionEvent::new(payload_data).with_task(task);
                ev.base.metadata = payload_metadata;
                ControllerEvent::TaskInteraction(ev)
            }
            "task_failed" => {
                let error_msg = payload_data
                    .first()
                    .and_then(|df| df.as_text())
                    .unwrap_or("Unknown error")
                    .to_string();
                let mut task = task;
                task.error_message = Some(error_msg.clone());
                // Java mutates the live task reference returned by `getTask`;
                // rust `get_task` returns owned clones, so persist the
                // side-effect with an explicit update (clean replace - only
                // `error_message` changed).
                self.task_manager.update_task(task.clone()).await;
                ControllerEvent::TaskFailed(TaskFailedEvent::new(&error_msg).with_task(task))
            }
            other => {
                log::warn!(
                    "DuplexTaskScheduler: ignoring unknown task event type '{}' for task {}",
                    other,
                    task_id
                );
                return;
            }
        };
        if let Err(e) = self
            .event_queue
            .publish_event(self.card.id(), session.session_id(), event)
            .await
        {
            log::error!(
                "DuplexTaskScheduler: failed to publish task event for task {}: {}",
                task_id,
                e
            );
        }
        // Java `Loggers.CONTROLLER.info("Published {} for task {}", payloadType,
        // taskId)`.
        log::info!("Published {} for task {}", payload_type, task_id);
    }

    /// Mirrors Java `handleTerminalChunkIfPresent(taskId, session, chunk)`:
    /// update status → publish → write for terminal chunks.
    ///
    /// @return `true` when the chunk was terminal and the stream loop should stop
    pub async fn handle_terminal_chunk_if_present(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
        chunk: &ControllerOutputChunk,
    ) -> bool {
        let payload_type = chunk.controller_payload.type_.as_str();
        let terminal_status = match payload_type {
            "task_completion" => {
                log::info!("Task {} completed", task_id);
                TaskStatus::Completed
            }
            "task_interaction" => {
                log::info!("Task {} requires interaction", task_id);
                TaskStatus::InputRequired
            }
            "task_failed" => {
                log::error!("Task {} failed", task_id);
                TaskStatus::Failed
            }
            _ => return false,
        };
        self.task_manager
            .update_task_status(task_id, terminal_status, None)
            .await;
        self.publish_task_event_safely(task_id, session, chunk).await;
        let _ = self.write_stream(session, task_id, chunk).await;
        true
    }

    /// Mirrors Java `areAllTasksCompleted(sessionId)`. Empty session-task list
    /// -> `true` (Java logs a warning + returns true). A task-manager ERROR
    /// returns `false` (Java's catch block) — never signals completion on a
    /// failed lookup.
    pub async fn are_all_tasks_completed(&self, session_id: &str) -> bool {
        let session_tasks = match self
            .task_manager
            .get_task(&TaskFilter::by_session_id(session_id))
            .await
        {
            Ok(tasks) => tasks,
            Err(e) => {
                log::error!("Error checking task completion status: {}", e);
                return false;
            }
        };
        if session_tasks.is_empty() {
            log::warn!(
                "DuplexTaskScheduler: no tasks found for session {} when checking completion",
                session_id
            );
            return true;
        }
        for t in &session_tasks {
            if t.status == TaskStatus::Submitted || t.status == TaskStatus::Working {
                return false;
            }
        }
        true
    }

    /// Mirrors Java `ensureSessionCompletionSignal(sessionId)`: in non-parallel
    /// mode, when all tasks are completed, write an `all_tasks_processed`
    /// terminal chunk to the session stream.
    pub async fn ensure_session_completion_signal(&self, session_id: &str) {
        if config_support::is_parallel_session_queries_enabled(Some(&*self.config.read().await)) {
            log::debug!(
                "Skipping session-level completion signal for session {} in parallel mode",
                session_id
            );
            return;
        }
        if !self.are_all_tasks_completed(session_id).await {
            log::info!("Not all tasks completed, continue");
            return;
        }
        log::info!(
            "All tasks completed for session {}, sending completion signal",
            session_id
        );
        let session = self.session_registry.get_session(session_id).await;
        let Some(session) = session else {
            log::warn!(
                "Session {} not found, cannot send completion signal",
                session_id
            );
            return;
        };
        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::all_tasks_processed(
                "All tasks have been successfully processed",
            ),
        )
        .with_last_chunk();
        if let Err(e) = session
            .get_inner()
            .write_stream(chunk.to_output_schema())
            .await
        {
            log::error!(
                "DuplexTaskScheduler: failed to write session completion signal for {}: {}",
                session_id,
                e
            );
        }
        log::info!("Completion signal sent for session {}", session_id);
    }
}
