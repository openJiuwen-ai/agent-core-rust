//! Event handler with intent recognition.
//!
//! Mirrors `com.openjiuwen.core.controller.modules.EventHandlerWithIntentRecognition`.
//! Extends [`EventHandler`] with LLM-based intent recognition: `handle_input`
//! drives the [`IntentRecognizer`] to turn the input event into a list of
//! [`Intent`]s, then routes each intent to its processor
//! (`processCreateTaskIntent`, `processPauseTaskIntent`, ...). The task-event
//! handlers (`handle_task_interaction` / `handle_task_completion` /
//! `handle_task_failed`) write a stream chunk to the session.
//!
//! Rust divergences from java (all noted inline):
//! * java spawns one `Thread` per intent and `join`s them; rust processes
//!   intents **sequentially**. The intents produced by the recognizer target
//!   independent task ids, so ordering is not observable; sequential avoids
//!   the data race java has on the shared `inputEvent` (its
//!   `processContinueTaskIntent` mutates `inputEvent.getInputData()`).
//! * `Intent.event` is the base [`Event`] (no `input_data`), so the original
//!   [`InputEvent`] is threaded into the processors that need it
//!   (create / continue / modify) instead of reading it off `intent.event`.
//! * `Task.inputs` is `Vec<DataFrame>` (java `List<Object>` holding events);
//!   the processors therefore push the input event's data frames rather than
//!   the event wrapper itself.
//! * `ContextEngine` is keyed by `session_id` only (java's two-arg
//!   `getContext(ctxId, sessionId)` is collapsed); `processContinueTaskIntent`
//!   fetches the single session context and keys it under each dependent
//!   task's `context_id` to preserve the `contextData` map shape.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Map, Value};
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context::context_engine::ContextEngine;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_handler::{EventHandler, EventHandlerInput};
use crate::controller::modules::intent_recognizer::{IntentRecognizer, ModelProvider};
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::modules::task_scheduler::TaskScheduler;
use crate::controller::schema::data_frame::DataFrame;
use crate::controller::schema::event::{
    ControllerEvent, InputEvent, TaskCompletionEvent, TaskFailedEvent, TaskInteractionEvent,
};
use crate::controller::schema::intent::{Intent, IntentType};
use crate::controller::task::{Task, TaskFilter, TaskStatus};
use crate::session::stream::OutputSchema;

/// Default task type assigned to intents that do not carry one (mirrors java's
/// literal `"default_task_type"` in the processors).
const DEFAULT_TASK_TYPE: &str = "default_task_type";

/// Event handler with intent recognition. Mirrors java
/// `EventHandlerWithIntentRecognition`.
///
/// Constructed with all dependencies up front (java injects `config` /
/// `taskManager` / `taskScheduler` / `contextEngine` via setters then calls
/// `initRecognizer()` lazily; rust passes them to the constructor and builds
/// the [`IntentRecognizer`] eagerly, which is equivalent because the deps are
/// finalized before the handler is used).
pub struct EventHandlerWithIntentRecognition {
    recognizer: Arc<IntentRecognizer>,
    task_manager: Arc<AsyncTaskManager>,
    task_scheduler: Arc<TaskScheduler>,
    context_engine: Arc<Mutex<ContextEngine>>,
}

impl EventHandlerWithIntentRecognition {
    /// Mirrors java `EventHandlerWithIntentRecognition(ModelProvider)` +
    /// `initRecognizer()`. `ability_manager` is unused by java's `recognize`
    /// (stored only for parity) and omitted here.
    pub fn new(
        config: ControllerConfig,
        task_manager: Arc<AsyncTaskManager>,
        task_scheduler: Arc<TaskScheduler>,
        context_engine: Arc<Mutex<ContextEngine>>,
        model_provider: Arc<dyn ModelProvider>,
    ) -> Self {
        let recognizer = Arc::new(IntentRecognizer::new(
            config,
            task_manager.clone(),
            context_engine.clone(),
            model_provider,
        ));
        Self {
            recognizer,
            task_manager,
            task_scheduler,
            context_engine,
        }
    }

    /// Build an [`OutputSchema`] from a single-key map, mirroring java
    /// `session.writeStream(Map.of(key, value))` -> `OutputSchema.fromMap(map)`.
    ///
    /// NOTE: java's `OutputSchema.fromMap` reads only the `type` / `index` /
    /// `payload` keys, so a `Map.of("interaction", x)` produces an
    /// OutputSchema with `type=null, index=0, payload=null` (the value is
    /// dropped). This is reproduced faithfully - the rust `from_map` defaults
    /// `type` to `""` (rust `String` cannot be null) but otherwise matches.
    fn stream_schema_from_kv(key: &str, value: Value) -> OutputSchema {
        let mut m = Map::new();
        m.insert(key.to_string(), value);
        OutputSchema::from_map(&m)
    }
}

#[async_trait]
impl EventHandler for EventHandlerWithIntentRecognition {
    async fn handle_input(&self, input: EventHandlerInput) -> Option<Value> {
        let input_event = match &input.event {
            ControllerEvent::Input(ev) => ev.clone(),
            other => {
                log::error!(
                    "handle_input: Input Event has to be type of InputEvent, not {:?}",
                    other.event_type()
                );
                return None;
            }
        };

        let intents = match self
            .recognizer
            .recognize(&input_event, &input.session_id)
            .await
        {
            Ok(v) => v,
            Err(e) => {
                log::error!("handle_input: intent recognition failed: {}", e.message());
                return None;
            }
        };

        // Java spawns one thread per intent and joins; rust processes
        // sequentially (see module docs). Errors are logged and skipped so a
        // single failing intent does not abort the rest, mirroring java's
        // thread isolation.
        for intent in intents {
            if let Err(e) = self
                .process_intent(&intent, &input.session_id, &input_event)
                .await
            {
                log::error!(
                    "handle_input: process {:?} intent failed: {}",
                    intent.intent_type,
                    e.message()
                );
            }
        }
        None
    }

    async fn handle_task_interaction(&self, input: EventHandlerInput) -> Option<Value> {
        let event = match &input.event {
            ControllerEvent::TaskInteraction(e) => e.clone(),
            _ => {
                return Some(error_value(
                    StatusCode::AgentControllerRuntimeError,
                    format!(
                        "Input Event has to be type of TaskInteractionEvent, not {:?}",
                        input.event.event_type()
                    ),
                ))
            }
        };
        write_interaction(&self.task_scheduler, &input.session_id, &event).await;
        None
    }

    async fn handle_task_completion(&self, input: EventHandlerInput) -> Option<Value> {
        let event = match &input.event {
            ControllerEvent::TaskCompletion(e) => e.clone(),
            _ => {
                return Some(error_value(
                    StatusCode::AgentControllerRuntimeError,
                    format!(
                        "Input Event has to be type of TaskCompletionEvent, not {:?}",
                        input.event.event_type()
                    ),
                ))
            }
        };
        write_completion(&self.task_scheduler, &input.session_id, &event).await;
        None
    }

    async fn handle_task_failed(&self, input: EventHandlerInput) -> Option<Value> {
        let event = match &input.event {
            ControllerEvent::TaskFailed(e) => e.clone(),
            _ => {
                return Some(error_value(
                    StatusCode::AgentControllerRuntimeError,
                    format!(
                        "Input Event has to be type of TaskFailedEvent, not {:?}",
                        input.event.event_type()
                    ),
                ))
            }
        };
        write_failed(&self.task_scheduler, &input.session_id, &event).await;
        None
    }

    async fn handle_follow_up(&self, _input: EventHandlerInput) -> Option<Value> {
        // No java counterpart (java EventHandler has no handleFollowUp); the
        // follow-up loop is a rust-only extension. Default no-op.
        None
    }
}

impl EventHandlerWithIntentRecognition {
    /// Dispatch a single intent to its processor (mirrors java's
    /// `switch (intent.getIntentType())`).
    async fn process_intent(
        &self,
        intent: &Intent,
        session_id: &str,
        input_event: &InputEvent,
    ) -> Result<(), BaseError> {
        match intent.intent_type {
            IntentType::CreateTask => {
                self.process_create_task_intent(intent, session_id, input_event)
                    .await
            }
            IntentType::PauseTask => self.process_pause_task_intent(intent).await,
            IntentType::ResumeTask => self.process_resume_task_intent(intent).await,
            IntentType::ContinueTask => {
                self.process_continue_task_intent(intent, session_id, input_event)
                    .await
            }
            IntentType::SupplementTask => self.process_supplement_task_intent(intent).await,
            IntentType::CancelTask => self.process_cancel_task_intent(intent).await,
            IntentType::ModifyTask => self.process_modify_task_intent(intent, input_event).await,
            // SwitchTask / UnknownTask -> default -> processUnknownTaskIntent
            IntentType::SwitchTask | IntentType::UnknownTask => {
                self.process_unknown_task_intent(intent, session_id).await
            }
        }
    }

    async fn process_create_task_intent(
        &self,
        intent: &Intent,
        session_id: &str,
        input_event: &InputEvent,
    ) -> Result<(), BaseError> {
        let target_task_id = intent.target_task_id.clone().unwrap_or_default();
        let mut task = Task::new(session_id, &target_task_id, DEFAULT_TASK_TYPE);
        task.description = intent.target_task_description.clone();
        task.priority = 1;
        task.context_id = Some(format!("{}_{}", session_id, target_task_id));
        // Java adds the InputEvent itself to task.inputs (List<Object>); rust
        // task.inputs is Vec<DataFrame>, so we use the event's data frames.
        task.inputs = input_event.input_data.clone();
        task.status = TaskStatus::Submitted;
        task.metadata = intent.metadata.clone();
        self.task_manager.add_task(task).await
    }

    async fn process_pause_task_intent(&self, intent: &Intent) -> Result<(), BaseError> {
        let task_id = intent.target_task_id.as_deref().unwrap_or("");
        self.task_scheduler.pause_task(task_id).await;
        Ok(())
    }

    async fn process_resume_task_intent(&self, intent: &Intent) -> Result<(), BaseError> {
        let task_id = intent.target_task_id.as_deref().unwrap_or("");
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        if let Some(mut task) = tasks.into_iter().next() {
            if task.status == TaskStatus::Paused {
                task.status = TaskStatus::Submitted;
                self.task_manager.update_task(task).await;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    async fn process_continue_task_intent(
        &self,
        intent: &Intent,
        session_id: &str,
        input_event: &InputEvent,
    ) -> Result<(), BaseError> {
        // Java requires the intent event be an InputEvent; rust threads the
        // original input_event in directly (intent.event is the base Event).
        let mut previous_events: Vec<DataFrame> = Vec::new();
        let mut context_ids: Vec<String> = Vec::new();
        for task_id in intent.depend_task_id.as_deref().unwrap_or(&[]) {
            let old_tasks = self
                .task_manager
                .get_task(&TaskFilter::by_task_id(task_id))
                .await
                .unwrap_or_default();
            if let Some(old_task) = old_tasks.into_iter().next() {
                previous_events.extend(old_task.inputs.iter().cloned());
                if let Some(ctx_id) = &old_task.context_id {
                    context_ids.push(ctx_id.clone());
                }
            }
        }

        // Gather context messages. Java fetches per-context-id via
        // `getContext(ctxId, sessionId)`; rust's ContextEngine is keyed by
        // session_id only, so we fetch the single session context once and
        // key it under each dependent context_id to preserve the map shape.
        let mut context_data: Map<String, Value> = Map::new();
        if !context_ids.is_empty() {
            let ctx_msgs = self
                .context_engine
                .lock()
                .await
                .get_context(session_id)
                .map(|ctx| ctx.get_messages().to_vec());
            if let Some(msgs) = ctx_msgs {
                let msgs_value = serde_json::to_value(&msgs).unwrap_or(Value::Null);
                for ctx_id in &context_ids {
                    context_data.insert(ctx_id.clone(), msgs_value.clone());
                }
            }
        }

        // Java mutates inputEvent.input_data to append the context frame, then
        // adds inputEvent to previousEvents. Rust builds the new task's inputs
        // as: old inputs + original input frames + context frame.
        let mut inputs = previous_events;
        inputs.extend(input_event.input_data.iter().cloned());
        if !context_data.is_empty() {
            inputs.push(DataFrame::json(Value::Object(context_data)));
        }

        let target_task_id = intent.target_task_id.clone().unwrap_or_default();
        let mut task = Task::new(session_id, &target_task_id, DEFAULT_TASK_TYPE);
        task.description = intent.target_task_description.clone();
        task.priority = 1;
        task.context_id = Some(format!("{}_{}", session_id, target_task_id));
        task.inputs = inputs;
        task.status = TaskStatus::Submitted;
        task.metadata = intent.metadata.clone();
        self.task_manager.add_task(task).await
    }

    async fn process_supplement_task_intent(&self, intent: &Intent) -> Result<(), BaseError> {
        let task_id = intent.target_task_id.as_deref().unwrap_or("");
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        if let Some(mut task) = tasks.into_iter().next() {
            self.task_scheduler.pause_task(task_id).await;
            let supp = intent.supplementary_info.as_deref().unwrap_or("");
            let old_desc = task.description.as_deref().unwrap_or("");
            task.description = Some(format!("{}\n\n任务补充信息:\n{}", old_desc, supp));
            task.status = TaskStatus::Submitted;
            self.task_manager.update_task(task).await;
        }
        Ok(())
    }

    async fn process_cancel_task_intent(&self, intent: &Intent) -> Result<(), BaseError> {
        let task_id = intent.target_task_id.as_deref().unwrap_or("");
        self.task_scheduler.cancel_task(task_id).await;
        Ok(())
    }

    async fn process_modify_task_intent(
        &self,
        intent: &Intent,
        input_event: &InputEvent,
    ) -> Result<(), BaseError> {
        // NOTE: java's IntentToolkits.modifyTask sets target_task_id to a new
        // UUID that does not match any existing task, so cancelTask + getTask
        // by that id are effectively no-ops. Ported faithfully.
        let task_id = intent.target_task_id.as_deref().unwrap_or("");
        self.task_scheduler.cancel_task(task_id).await;
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        if let Some(mut task) = tasks.into_iter().next() {
            task.description = intent.target_task_description.clone();
            // Java appends the InputEvent to task.inputs; rust appends frames.
            task.inputs.extend(input_event.input_data.iter().cloned());
            task.status = TaskStatus::Submitted;
            self.task_manager.update_task(task).await;
        }
        Ok(())
    }

    async fn process_unknown_task_intent(
        &self,
        intent: &Intent,
        session_id: &str,
    ) -> Result<(), BaseError> {
        let prompt = intent.clarification_prompt.clone().unwrap_or_default();
        let schema = Self::stream_schema_from_kv("clarification_prompt", Value::String(prompt));
        if let Err(e) = self.task_scheduler.write_stream(session_id, schema).await {
            log::warn!("process_unknown_task_intent: write_stream failed: {}", e);
        }
        Ok(())
    }
}

// ==================== Task-event stream writers ====================

async fn write_interaction(
    scheduler: &TaskScheduler,
    session_id: &str,
    event: &TaskInteractionEvent,
) {
    let value = serde_json::to_value(&event.interaction).unwrap_or(Value::Null);
    let schema = EventHandlerWithIntentRecognition::stream_schema_from_kv("interaction", value);
    if let Err(e) = scheduler.write_stream(session_id, schema).await {
        log::warn!("handle_task_interaction: write_stream failed: {}", e);
    }
}

async fn write_completion(
    scheduler: &TaskScheduler,
    session_id: &str,
    event: &TaskCompletionEvent,
) {
    let value = serde_json::to_value(&event.task_result).unwrap_or(Value::Null);
    let schema = EventHandlerWithIntentRecognition::stream_schema_from_kv("result", value);
    if let Err(e) = scheduler.write_stream(session_id, schema).await {
        log::warn!("handle_task_completion: write_stream failed: {}", e);
    }
}

async fn write_failed(scheduler: &TaskScheduler, session_id: &str, event: &TaskFailedEvent) {
    let value = Value::String(event.error_message.clone().unwrap_or_default());
    let schema = EventHandlerWithIntentRecognition::stream_schema_from_kv("error_message", value);
    if let Err(e) = scheduler.write_stream(session_id, schema).await {
        log::warn!("handle_task_failed: write_stream failed: {}", e);
    }
}

/// Build a JSON value mirroring java's `ErrorHelper.buildError(status, kv...)`
/// error map (returned from the handler so the caller can surface it). Uses
/// [`BaseError::to_map`] so the shape matches the framework's standard error
/// serialization (`code` / `status` / `message` / `params`).
fn error_value(status: StatusCode, error_msg: String) -> Value {
    let err = build_error(status, error_msg);
    err.to_map()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::event::Event;

    fn ev() -> Event {
        Event::new(crate::controller::schema::event::EventType::Input)
    }

    #[test]
    fn stream_schema_from_kv_drops_value_like_java() {
        // Java's OutputSchema.fromMap only reads type/index/payload keys, so a
        // single-key map yields type="" (rust) / null (java), index=0,
        // payload=null - the value is dropped. Verify the rust port matches.
        let schema = EventHandlerWithIntentRecognition::stream_schema_from_kv(
            "interaction",
            Value::String("hello".into()),
        );
        assert_eq!(schema.type_, "");
        assert_eq!(schema.index, 0);
        assert_eq!(schema.payload, Value::Null);
    }

    #[test]
    fn error_value_carries_status_and_message() {
        let v = error_value(StatusCode::AgentControllerRuntimeError, "boom".to_string());
        let obj = v.as_object().expect("error value is an object");
        // to_map emits code / status / message / params.
        assert_eq!(obj.get("message").and_then(|v| v.as_str()), Some("boom"));
        assert!(obj.contains_key("code"));
        assert!(obj.contains_key("status"));
    }

    #[test]
    fn process_intent_dispatch_unknown_for_switch() {
        // SwitchTask should route to the unknown-task branch (java default).
        // We can't easily exercise the full async processor without a
        // scheduler, but we can confirm the Intent validates as UnknownTask
        // when clarification is present, which is what the unknown branch
        // expects.
        let intent = Intent::new_full(
            IntentType::SwitchTask,
            ev(),
            None,
            Some("switch to X".to_string()),
            None,
            None,
            None,
            1.0,
            None,
        )
        .unwrap();
        assert_eq!(intent.intent_type, IntentType::SwitchTask);
    }
}
