use futures::StreamExt;
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context_engine::engine::ContextEngine;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_handler::EventHandler;
use crate::controller::modules::event_queue::EventQueue;
use crate::controller::modules::task_executor::{TaskExecutor, TaskExecutorDependencies};
use crate::controller::modules::task_manager::{AsyncTaskManager, TaskManagerState};
use crate::controller::modules::task_scheduler::TaskScheduler;
use crate::controller::schema::controller_output::{
    ControllerOutput, ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::event::{EventType, InputEvent};
use crate::session::session::{create_agent_session, Session};
use crate::session::session_api::SessionApi;
use crate::single_agent::ability::BaseAbilityManager;
use crate::single_agent::agent_card::AgentCard;

/// Controller — manages task lifecycle, event handling, and streaming output.
///
/// Coordinates TaskManager, EventQueue, TaskScheduler, and EventHandler.
pub struct Controller {
    card: AgentCard,
    config: ControllerConfig,
    ability_manager: Arc<Mutex<BaseAbilityManager>>,
    context_engine: Arc<Mutex<ContextEngine>>,
    task_manager: Arc<AsyncTaskManager>,
    event_queue: Arc<EventQueue>,
    task_scheduler: Arc<TaskScheduler>,
    event_handler: Arc<Mutex<Option<Arc<dyn EventHandler>>>>,
    started: Arc<Mutex<bool>>,
}

impl Controller {
    pub fn init(
        card: AgentCard,
        config: ControllerConfig,
        ability_manager: BaseAbilityManager,
        context_engine: ContextEngine,
    ) -> Self {
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));
        let event_queue = Arc::new(EventQueue::new(config.clone()));
        let ability_manager = Arc::new(Mutex::new(ability_manager));
        let context_engine = Arc::new(Mutex::new(context_engine));
        let scheduler = Arc::new(TaskScheduler::new(
            card.clone(),
            config.clone(),
            task_manager.clone(),
            ability_manager.clone(),
            context_engine.clone(),
            event_queue.clone(),
        ));

        Self {
            card,
            config,
            ability_manager,
            context_engine,
            task_manager,
            event_queue,
            task_scheduler: scheduler,
            event_handler: Arc::new(Mutex::new(None)),
            started: Arc::new(Mutex::new(false)),
        }
    }

    pub async fn set_event_handler(&self, handler: Arc<dyn EventHandler>) {
        let mut eh = self.event_handler.lock().await;
        *eh = Some(handler.clone());
        self.event_queue.set_event_handler(handler).await;
    }

    pub async fn add_task_executor(
        &self,
        task_type: &str,
        builder: Box<
            dyn Fn(
                    TaskExecutorDependencies,
                )
                    -> Box<dyn crate::controller::modules::task_executor::TaskExecutor>
                + Send
                + Sync,
        >,
    ) {
        let mut registry = self.task_scheduler.task_executor_registry().lock().await;
        registry.add_task_executor(task_type, builder);
    }

    pub async fn remove_task_executor(&self, task_type: &str) {
        let mut registry = self.task_scheduler.task_executor_registry().lock().await;
        registry.remove_task_executor(task_type);
    }

    /// Resolve a [`TaskExecutor`] for a task type (mirrors java
    /// `getTaskExecutor(taskType, dependencies)`). Delegates to the
    /// scheduler's registry.
    pub async fn get_task_executor(
        &self,
        task_type: &str,
        dependencies: TaskExecutorDependencies,
    ) -> Result<Box<dyn TaskExecutor>, BaseError> {
        let registry = self.task_scheduler.task_executor_registry().lock().await;
        registry.get_task_executor(task_type, dependencies)
    }

    /// Start the controller (mirrors java `start`): start the event queue,
    /// re-bind the event handler if one is set, start the task scheduler, and
    /// mark started. Idempotent.
    pub async fn start(&self) {
        self.event_queue.start();
        // Re-bind the handler to the queue (java: eventQueue.setEventHandler).
        let handler = self.event_handler.lock().await.clone();
        if let Some(handler) = handler {
            self.event_queue.set_event_handler(handler).await;
        }
        self.task_scheduler.start().await;
        let mut started = self.started.lock().await;
        *started = true;
    }

    /// Stop the controller (mirrors java `stop`): stop the scheduler, stop the
    /// event queue, clear started.
    pub async fn stop(&self) {
        self.task_scheduler.stop().await;
        self.event_queue.stop().await;
        let mut started = self.started.lock().await;
        *started = false;
    }

    /// Update the controller config and propagate to the task manager, event
    /// queue, and task scheduler (mirrors java `setConfig`). Each component
    /// keeps its own config snapshot; already-running tasks are unaffected.
    ///
    /// Requires `&mut self` because the controller's own config snapshot is an
    /// owned field - call before sharing the controller via `Arc`, or via
    /// `Arc::get_mut`. The component-level `set_config` calls are `&self`
    /// (interior mutability) and propagate immediately.
    ///
    /// NOTE: java additionally calls `eventHandler.setConfig(config)`; the rust
    /// `EventHandler` trait has no `set_config`, so handler config is NOT
    /// propagated (handlers capture config at construction).
    pub async fn set_config(&mut self, config: ControllerConfig) {
        self.config = config.clone();
        self.task_manager.set_config(config.clone()).await;
        self.event_queue.set_config(config.clone()).await;
        self.task_scheduler.set_config(config).await;
    }

    /// Replace the controller's context engine (mirrors java `setContextEngine`).
    ///
    /// Shallow - like java, only updates the controller's field; the task
    /// scheduler / event handler keep their originally-injected context engine.
    /// Requires `&mut self` (see [`Controller::set_config`]).
    pub fn set_context_engine(&mut self, context_engine: ContextEngine) {
        self.context_engine = Arc::new(Mutex::new(context_engine));
    }

    /// Replace the controller's ability manager (mirrors java
    /// `setAbilityManager`). Shallow (see [`Controller::set_context_engine`]).
    /// Requires `&mut self` (see [`Controller::set_config`]).
    pub fn set_ability_manager(&mut self, ability_manager: BaseAbilityManager) {
        self.ability_manager = Arc::new(Mutex::new(ability_manager));
    }

    async fn ensure_started(&self) {
        // Check-then-start without holding the `started` lock across `start()`
        // (start() re-locks `started`; tokio::Mutex is not reentrant). start()
        // is idempotent, so a benign race here is harmless.
        let needs_start = !*self.started.lock().await;
        if needs_start {
            self.start().await;
        }
    }

    async fn restore_task_manager_state(&self, session_id: &str, session: &Session) -> bool {
        let state_json = session.get_state("controller");
        if state_json.is_none() {
            self.task_manager.clear_state().await;
            return false;
        }

        let controller_state = state_json.unwrap();
        if let Some(tm_state) = controller_state.get("task_manager_state") {
            let state_result: Result<TaskManagerState, _> =
                serde_json::from_value(tm_state.clone());
            if let Ok(state) = state_result {
                self.task_manager.load_state(state).await;
                return true;
            }
        }

        self.task_manager.clear_state().await;
        false
    }

    async fn save_task_manager_state(&self, session: &mut Session) {
        if !self.config.enable_task_persistence {
            return;
        }

        let state = self.task_manager.get_state().await;
        let controller_state = serde_json::json!({
            "task_manager_state": state,
        });
        let mut map = std::collections::HashMap::new();
        map.insert("controller".to_string(), controller_state);
        let _ = session.update_state(&map);
    }

    /// Streaming execution — main Controller.stream() flow.
    pub async fn stream(
        &self,
        inputs: InputEvent,
        mut session: Session,
    ) -> Result<(Vec<ControllerOutputChunk>, Session), BaseError> {
        self.ensure_started().await;

        let session_id = session.get_session_id().to_string();

        // Restore state
        self.restore_task_manager_state(&session_id, &session).await;

        // Subscribe to events
        self.event_queue
            .subscribe(self.card.id(), &session_id)
            .await
            .ok();

        // Publish input event
        self.event_queue
            .publish_event(
                self.card.id(),
                &session_id,
                crate::controller::schema::event::ControllerEvent::Input(inputs.clone()),
            )
            .await?;

        // Take the stream receiver BEFORE registering the session: the scheduler
        // holds the session (and its stream_tx) so task executors can write
        // output chunks via write_stream; we hold the matching rx. (Previously a
        // separate scheduler_session was registered, leaving executors writing
        // to a channel nobody read.)
        let rx = session.take_stream_rx();
        self.task_scheduler
            .register_session(&session_id, session)
            .await;

        // Submit the default task for this input. The Rust controller has no
        // matchers (3e gap), so every input routes to default_task_type; the
        // executor for that type (e.g. the built-in ReAct executor wired at
        // JniControllerAgent.create) does the real work. This MUST happen
        // before the completion check below, so the session has an active
        // (Submitted) task and the check doesn't prematurely signal completion.
        let task = crate::controller::task::Task::new(
            &session_id,
            &format!("task_{}", inputs.base.event_id),
            "react",
        )
        .with_inputs(inputs.input_data.clone());
        self.task_manager.add_task(task).await?;
        self.task_scheduler.notify_task_submitted();

        // With a Submitted (active) task present, this won't prematurely signal
        // completion; the executor's spawned task calls
        // maybe_send_completion_signal once it finishes.
        self.task_scheduler
            .ensure_session_completion_signal(&session_id)
            .await;

        let mut chunks = Vec::new();

        if let Some(rx) = rx {
            let mut stream = tokio_stream::wrappers::ReceiverStream::new(rx);

            let first_timeout =
                tokio::time::Duration::from_secs_f64(self.config.stream_first_frame_timeout);

            let first_result = tokio::time::timeout(first_timeout, stream.next()).await;
            match first_result {
                Ok(Some(schema)) => {
                    if let Some(chunk) = ControllerOutputChunk::from_output_schema(&schema) {
                        if !chunk.controller_payload.is_completion_signal() {
                            chunks.push(chunk);
                        }
                    } else {
                        chunks.push(ControllerOutputChunk::new(
                            0,
                            ControllerOutputPayload::processing(vec![
                                crate::controller::schema::data_frame::DataFrame::json(
                                    schema.payload.clone(),
                                ),
                            ]),
                        ));
                    }

                    while let Some(schema) = stream.next().await {
                        if let Some(chunk) = ControllerOutputChunk::from_output_schema(&schema) {
                            if chunk.controller_payload.is_completion_signal() {
                                break;
                            }
                            chunks.push(chunk);
                        }
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    // Cleanup before returning the error.
                    let _ = self.task_scheduler.remove_session(&session_id).await;
                    self.event_queue
                        .unsubscribe(self.card.id(), &session_id)
                        .await;
                    return Err(build_error(
                        StatusCode::AgentControllerRuntimeError,
                        "Stream first frame timeout",
                    ));
                }
            }
        }

        // Cleanup: retrieve the session back from the scheduler (it owns the
        // session executors wrote to) so task-manager state can be saved, then
        // drop it. ControllerAgent.invoke discards the returned session (it only
        // keeps the chunks), so we return a fresh empty session.
        if let Some(session_arc) = self.task_scheduler.remove_session(&session_id).await {
            let mut s = session_arc.lock().await;
            self.save_task_manager_state(&mut s).await;
        }
        self.event_queue
            .unsubscribe(self.card.id(), &session_id)
            .await;

        Ok((
            chunks,
            create_agent_session(Some(&session_id), Some(self.card.id())),
        ))
    }

    /// Batch execution — invoke the controller and collect all output.
    pub async fn invoke(
        &self,
        inputs: InputEvent,
        session: Session,
    ) -> Result<ControllerOutput, BaseError> {
        let (chunks, _session) = self.stream(inputs, session).await?;
        Ok(ControllerOutput::new(
            EventType::TaskCompletion.as_str(),
            chunks,
        ))
    }

    pub fn card(&self) -> &AgentCard {
        &self.card
    }
    pub fn config(&self) -> &ControllerConfig {
        &self.config
    }
    pub fn ability_manager(&self) -> &Arc<Mutex<BaseAbilityManager>> {
        &self.ability_manager
    }
    pub fn context_engine(&self) -> &Arc<Mutex<ContextEngine>> {
        &self.context_engine
    }
    pub fn task_manager(&self) -> &Arc<AsyncTaskManager> {
        &self.task_manager
    }
    pub fn task_scheduler(&self) -> &Arc<TaskScheduler> {
        &self.task_scheduler
    }
    pub fn event_queue(&self) -> &Arc<EventQueue> {
        &self.event_queue
    }
    pub fn event_handler(&self) -> &Arc<Mutex<Option<Arc<dyn EventHandler>>>> {
        &self.event_handler
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::modules::event_handler::{EventHandler, EventHandlerInput};
    use async_trait::async_trait;

    struct MockEventHandler;

    #[async_trait]
    impl EventHandler for MockEventHandler {
        async fn handle_input(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
            Some(serde_json::json!({"status": "handled"}))
        }
        async fn handle_task_interaction(
            &self,
            _input: EventHandlerInput,
        ) -> Option<serde_json::Value> {
            None
        }
        async fn handle_task_completion(
            &self,
            _input: EventHandlerInput,
        ) -> Option<serde_json::Value> {
            None
        }
        async fn handle_task_failed(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
            None
        }
        async fn handle_follow_up(&self, _input: EventHandlerInput) -> Option<serde_json::Value> {
            None
        }
    }

    #[tokio::test]
    async fn controller_init() {
        let card = AgentCard::new("ctrl1", "Controller", "A test controller");
        let config = ControllerConfig::default();
        let ability_mgr = BaseAbilityManager::new();
        let ctx_engine = ContextEngine::new(
            crate::context_engine::context_engine_config::ContextEngineConfig::default(),
        );

        let controller = Controller::init(card, config, ability_mgr, ctx_engine);
        assert_eq!(controller.card().id(), "ctrl1");
    }

    #[tokio::test]
    async fn controller_set_event_handler() {
        let card = AgentCard::new("ctrl1", "Controller", "A test controller");
        let config = ControllerConfig::default();
        let ability_mgr = BaseAbilityManager::new();
        let ctx_engine = ContextEngine::new(
            crate::context_engine::context_engine_config::ContextEngineConfig::default(),
        );

        let controller = Controller::init(card, config, ability_mgr, ctx_engine);
        controller
            .set_event_handler(Arc::new(MockEventHandler))
            .await;

        let handler = controller.event_handler().lock().await;
        assert!(handler.is_some());
    }
}
