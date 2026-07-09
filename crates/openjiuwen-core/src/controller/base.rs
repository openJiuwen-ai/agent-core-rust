use std::sync::Arc;
use tokio::sync::Mutex;
use futures::StreamExt;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::context_engine::engine::ContextEngine;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_handler::EventHandler;
use crate::controller::modules::event_queue::EventQueue;
use crate::controller::modules::task_executor::TaskExecutorDependencies;
use crate::controller::modules::task_manager::{AsyncTaskManager, TaskManagerState};
use crate::controller::modules::task_scheduler::TaskScheduler;
use crate::controller::schema::controller_output::{ControllerOutput, ControllerOutputChunk, ControllerOutputPayload};
use crate::controller::schema::event::{EventType, InputEvent};
use crate::session::session::{Session, create_agent_session};
use crate::single_agent::ability::AbilityManager;
use crate::single_agent::card::AgentCard;

/// Controller — manages task lifecycle, event handling, and streaming output.
///
/// Coordinates TaskManager, EventQueue, TaskScheduler, and EventHandler.
pub struct Controller {
    card: AgentCard,
    config: ControllerConfig,
    ability_manager: Arc<Mutex<AbilityManager>>,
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
        ability_manager: AbilityManager,
        context_engine: ContextEngine,
    ) -> Self {
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));
        let event_queue = Arc::new(EventQueue::new(config.clone()));
        let scheduler = Arc::new(TaskScheduler::new(config.clone(), task_manager.clone()));

        Self {
            card,
            config,
            ability_manager: Arc::new(Mutex::new(ability_manager)),
            context_engine: Arc::new(Mutex::new(context_engine)),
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
        builder: Box<dyn Fn(TaskExecutorDependencies) -> Box<dyn crate::controller::modules::task_executor::TaskExecutor> + Send + Sync>,
    ) {
        let mut registry = self.task_scheduler.task_executor_registry().lock().await;
        registry.add_task_executor(task_type, builder);
    }

    pub async fn remove_task_executor(&self, task_type: &str) {
        let mut registry = self.task_scheduler.task_executor_registry().lock().await;
        registry.remove_task_executor(task_type);
    }

    async fn ensure_started(&self) {
        let mut started = self.started.lock().await;
        if !*started {
            self.task_scheduler.start().await;
            *started = true;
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
            let state_result: Result<TaskManagerState, _> = serde_json::from_value(tm_state.clone());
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
        session.update_state(map);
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

        // Register session in task scheduler (session with stream tx for writing output)
        let scheduler_session = create_agent_session(Some(&session_id), Some(self.card.id()));
        self.task_scheduler.register_session(&session_id, scheduler_session).await;

        // Subscribe to events
        self.event_queue.subscribe(self.card.id(), &session_id).await.ok();

        // Publish input event
        self.event_queue.publish_event(
            self.card.id(),
            &session_id,
            inputs.base.clone(),
        ).await?;

        // Check if any tasks were created
        self.task_scheduler.ensure_session_completion_signal(&session_id).await;

        // Take the stream receiver before reading
        let rx = session.take_stream_rx();
        let mut chunks = Vec::new();

        if let Some(rx) = rx {
            let mut stream = tokio_stream::wrappers::ReceiverStream::new(rx);

            let first_timeout = tokio::time::Duration::from_secs_f64(self.config.stream_first_frame_timeout);

            let first_result = tokio::time::timeout(first_timeout, stream.next()).await;
            match first_result {
                Ok(Some(schema)) => {
                    if let Some(chunk) = ControllerOutputChunk::from_output_schema(&schema) {
                        if !chunk.payload.is_completion_signal() {
                            chunks.push(chunk);
                        }
                    } else {
                        chunks.push(ControllerOutputChunk::new(0, ControllerOutputPayload::processing(
                            vec![crate::controller::schema::dataframe::DataFrame::json(schema.payload.clone())]
                        )));
                    }

                    while let Some(schema) = stream.next().await {
                        if let Some(chunk) = ControllerOutputChunk::from_output_schema(&schema) {
                            if chunk.payload.is_completion_signal() {
                                break;
                            }
                            chunks.push(chunk);
                        }
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    return Err(build_error(StatusCode::AgentControllerRuntimeError, "Stream first frame timeout"));
                }
            }
        }

        // Cleanup
        self.save_task_manager_state(&mut session).await;
        self.event_queue.unsubscribe(self.card.id(), &session_id).await;
        self.task_scheduler.remove_session(&session_id).await;

        Ok((chunks, session))
    }

    /// Batch execution — invoke the controller and collect all output.
    pub async fn invoke(
        &self,
        inputs: InputEvent,
        session: Session,
    ) -> Result<ControllerOutput, BaseError> {
        let (chunks, _session) = self.stream(inputs, session).await?;
        Ok(ControllerOutput::new(EventType::TaskCompletion.as_str(), chunks))
    }

    pub fn card(&self) -> &AgentCard { &self.card }
    pub fn config(&self) -> &ControllerConfig { &self.config }
    pub fn ability_manager(&self) -> &Arc<Mutex<AbilityManager>> { &self.ability_manager }
    pub fn context_engine(&self) -> &Arc<Mutex<ContextEngine>> { &self.context_engine }
    pub fn task_manager(&self) -> &Arc<AsyncTaskManager> { &self.task_manager }
    pub fn task_scheduler(&self) -> &Arc<TaskScheduler> { &self.task_scheduler }
    pub fn event_queue(&self) -> &Arc<EventQueue> { &self.event_queue }
    pub fn event_handler(&self) -> &Arc<Mutex<Option<Arc<dyn EventHandler>>>> { &self.event_handler }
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
        async fn handle_task_interaction(&self, _input: EventHandlerInput) -> Option<serde_json::Value> { None }
        async fn handle_task_completion(&self, _input: EventHandlerInput) -> Option<serde_json::Value> { None }
        async fn handle_task_failed(&self, _input: EventHandlerInput) -> Option<serde_json::Value> { None }
        async fn handle_follow_up(&self, _input: EventHandlerInput) -> Option<serde_json::Value> { None }
    }

    #[tokio::test]
    async fn controller_init() {
        let card = AgentCard::new("ctrl1", "Controller", "A test controller");
        let config = ControllerConfig::default();
        let ability_mgr = AbilityManager::new();
        let ctx_engine = ContextEngine::new(crate::context_engine::config::ContextEngineConfig::default());

        let controller = Controller::init(card, config, ability_mgr, ctx_engine);
        assert_eq!(controller.card().id(), "ctrl1");
    }

    #[tokio::test]
    async fn controller_set_event_handler() {
        let card = AgentCard::new("ctrl1", "Controller", "A test controller");
        let config = ControllerConfig::default();
        let ability_mgr = AbilityManager::new();
        let ctx_engine = ContextEngine::new(crate::context_engine::config::ContextEngineConfig::default());

        let controller = Controller::init(card, config, ability_mgr, ctx_engine);
        controller.set_event_handler(Arc::new(MockEventHandler)).await;

        let handler = controller.event_handler().lock().await;
        assert!(handler.is_some());
    }
}
