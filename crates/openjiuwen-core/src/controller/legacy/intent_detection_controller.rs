//! Legacy intent-detection controller with task routing support. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.IntentDetectionController`.
//!
//! Supports real-time interruption: cancels running handlers and tasks when a
//! new request arrives for the same conversation.
//!
//! # Java -> Rust mapping
//! - Java `IntentDetectionController extends BaseController` (abstract, with
//!   abstract `intentDetection` / `execTask` / `interruptTask`) -> rust
//!   [`IntentDetectionController`] struct holding an [`Arc<BaseController>`]
//!   plus an [`Arc<dyn LegacyIntentDetector>`] (the abstract-method contract).
//! - Real-time interruption: java cancels the processing `Thread` via
//!   `Thread.interrupt()` and the `TaskQueue` running `Future` via
//!   `Future.cancel(true)`. Rust aborts the spawned `handle_event` task
//!   ([`BaseController::abort_processing_handler`]) and the registered
//!   [`tokio::task::JoinHandle`] ([`TaskQueue::cancel_running_task`]).
//! - `handleEvent`'s `Thread.interrupted()` catch (cancelled map) is handled
//!   by [`crate::controller::legacy::base_controller::BaseControllerHandler`]
//!   (the spawned-task `await` resolves to `Err` on abort).
//!
//! # Divergences (documented)
//! - `handleDefaultResponse`: java guards `writeStream` behind `instanceof
//!   AgentSessionApi`. Rust types the session as `Arc<AgentSessionApi>` (always
//!   an `AgentSessionApi`), so the guard is dropped - `write_stream` is always
//!   called.
//! - `handleResume`: `task.input.arguments` is set to the serialized
//!   `InteractiveInput` (`serde_json::to_value`). Java stores the
//!   `InteractiveInput` object directly; the serde round-trip is lossless.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::task::JoinHandle;

use crate::context_engine::engine::ContextEngine;
use crate::controller::legacy::base_controller::{
    conversation_id_from_inputs, BaseController, GroupRouter, LegacyEventHandler,
};
use crate::controller::legacy::event::{Event, EventContent};
use crate::controller::legacy::task::{Task, TaskStatus};
use crate::session::agent_session::AgentSessionApi;
use crate::session::interaction::InteractiveInput;
use crate::session::stream::OutputSchema;

/// Intent type. Mirrors Java `IntentDetectionController.IntentType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IntentType {
    ExecNewTask,
    ResumeTask,
    CancelTask,
    DefaultResponse,
    Unknown,
}

impl Default for IntentType {
    fn default() -> Self {
        IntentType::Unknown
    }
}

/// Detected intent. Mirrors Java `IntentDetectionController.Intent` (lombok
/// `@Data @Builder` POJO).
#[derive(Debug, Clone, PartialEq)]
pub struct Intent {
    pub intent_type: IntentType,
    pub task: Option<Task>,
    pub workflow: Option<Value>,
    pub metadata: serde_json::Map<String, Value>,
}

impl Intent {
    pub fn new() -> Self {
        Self {
            intent_type: IntentType::Unknown,
            task: None,
            workflow: None,
            metadata: serde_json::Map::new(),
        }
    }
}

impl Default for Intent {
    fn default() -> Self {
        Self::new()
    }
}

/// The abstract-method contract java `IntentDetectionController` defers to its
/// subclass (`intentDetection` / `execTask` / `interruptTask`). Rust injects an
/// `Arc<dyn LegacyIntentDetector>` instead of subclassing.
#[async_trait]
pub trait LegacyIntentDetector: Send + Sync {
    /// Detect the intent for an event. Mirrors java `intentDetection` (may
    /// return `None` -> `handleUnknownIntent`).
    async fn intent_detection(
        &self,
        event: &Event,
        session: Arc<AgentSessionApi>,
    ) -> Option<Intent>;

    /// Execute a task. Mirrors java `execTask(Event.EventContent, Task, Session)`.
    async fn exec_task(
        &self,
        message_content: &EventContent,
        task: &mut Task,
        session: Arc<AgentSessionApi>,
    ) -> Value;

    /// Interrupt a task. Mirrors java `interruptTask(Task, Session)`.
    async fn interrupt_task(&self, task: &mut Task, session: Arc<AgentSessionApi>) -> Value;
}

/// Tracked running task info. Mirrors java
/// `IntentDetectionController.RunningTaskInfo`.
pub struct RunningTaskInfo {
    pub task: Task,
    pub handle: Option<JoinHandle<()>>,
    pub target_id: String,
    pub start_time: u128,
}

/// Per-conversation running-task registry. Mirrors java
/// `IntentDetectionController.TaskQueue`.
///
/// Java's `Future<?>` becomes [`JoinHandle<()>`]; `Future.cancel(true)` becomes
/// [`JoinHandle::abort`].
pub struct TaskQueue {
    running_tasks: StdMutex<HashMap<String, RunningTaskInfo>>,
}

impl TaskQueue {
    pub fn new() -> Self {
        Self {
            running_tasks: StdMutex::new(HashMap::new()),
        }
    }

    /// Register a running task (mirrors java `registerTask`).
    pub fn register_task(
        &self,
        conversation_id: &str,
        task: Task,
        handle: JoinHandle<()>,
        target_id: impl Into<String>,
    ) {
        let info = RunningTaskInfo {
            task,
            handle: Some(handle),
            target_id: target_id.into(),
            start_time: now_millis(),
        };
        self.running_tasks
            .lock()
            .unwrap()
            .insert(conversation_id.to_string(), info);
    }

    /// Cancel the running task for a conversation (mirrors java
    /// `cancelRunningTask`). Aborts the tracked handle. Returns `false` when no
    /// task / handle is registered.
    pub fn cancel_running_task(&self, conversation_id: &str) -> bool {
        let info = self
            .running_tasks
            .lock()
            .unwrap()
            .get(conversation_id)
            .map(|i| i.handle.is_some());
        if info != Some(true) {
            return false;
        }
        let handle = self
            .running_tasks
            .lock()
            .unwrap()
            .get_mut(conversation_id)
            .and_then(|i| i.handle.take());
        if let Some(handle) = handle {
            handle.abort();
            true
        } else {
            false
        }
    }

    /// Unregister a task (mirrors java `unregisterTask`).
    pub fn unregister_task(&self, conversation_id: &str) {
        self.running_tasks.lock().unwrap().remove(conversation_id);
    }

    /// Whether a running task is registered (mirrors java `hasRunningTask`).
    pub fn has_running_task(&self, conversation_id: &str) -> bool {
        self.running_tasks
            .lock()
            .unwrap()
            .contains_key(conversation_id)
    }

    /// Find a running task's info (mirrors java `findTask`). Returns a cloned
    /// snapshot of the task + target id.
    pub fn find_task(&self, conversation_id: &str) -> Option<(Task, String)> {
        self.running_tasks
            .lock()
            .unwrap()
            .get(conversation_id)
            .map(|i| (i.task.clone(), i.target_id.clone()))
    }
}

impl Default for TaskQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Legacy intent-detection controller. Mirrors java
/// `IntentDetectionController`.
pub struct IntentDetectionController {
    /// The base controller machinery (msg-queue-backed invoke).
    pub base: Arc<BaseController>,
    detector: Arc<dyn LegacyIntentDetector>,
    task_queue: TaskQueue,
}

impl IntentDetectionController {
    /// Construct (replaces java's subclass + `setupFromAgent`). Wires the
    /// controller as its own [`LegacyEventHandler`] via a [`Weak`] back-ref
    /// (no `Arc` cycle leak).
    pub fn new(
        config: Value,
        context_engine: Option<Arc<tokio::sync::Mutex<ContextEngine>>>,
        detector: Arc<dyn LegacyIntentDetector>,
        group: Option<Arc<dyn GroupRouter>>,
    ) -> Arc<Self> {
        let base = Arc::new(BaseController::new(config, context_engine));
        if let Some(group) = group {
            base.set_group(group);
        }
        let controller = Arc::new(Self {
            base,
            detector,
            task_queue: TaskQueue::new(),
        });
        // Register a `Weak<dyn LegacyEventHandler>` back-ref. Coerce to the
        // trait object first so `Arc::downgrade` yields the right `Weak` type
        // (no `Arc` cycle leak - the base holds only a weak ref to self).
        let handler_arc: Arc<dyn LegacyEventHandler> = controller.clone();
        controller.base.set_handler(Arc::downgrade(&handler_arc));
        controller
    }

    /// Access the task queue (for concrete detectors to register/cancel
    /// running tasks).
    pub fn task_queue(&self) -> &TaskQueue {
        &self.task_queue
    }

    /// Invoke with real-time interruption. Mirrors java
    /// `IntentDetectionController.invoke` - cancels the in-flight handler and
    /// any running task for the conversation before delegating to the base
    /// `invoke`.
    pub async fn invoke(&self, inputs: &Value, session: Arc<AgentSessionApi>) -> Value {
        let conversation_id = conversation_id_from_inputs(inputs);

        // Cancel processing handler BEFORE sending the new message.
        if self.base.abort_processing_handler(&conversation_id) {
            log::info!(
                "[IntentDetectionController] New request received, cancelling processing handler for {}",
                conversation_id
            );
        }

        // Also cancel any running task in the TaskQueue.
        if self.task_queue.has_running_task(&conversation_id) {
            log::info!(
                "[IntentDetectionController] Also cancelling running task for {}",
                conversation_id
            );
            self.task_queue.cancel_running_task(&conversation_id);
        }

        self.base.invoke(inputs, session).await
    }

    // -- handleEvent dispatch (java protected methods) --

    async fn handle_new_task(
        &self,
        event: &Event,
        intent: &mut Intent,
        session: Arc<AgentSessionApi>,
    ) -> Value {
        let Some(task) = intent.task.as_mut() else {
            return json!({ "status": "error", "message": "Task not found in intent" });
        };
        task.status = TaskStatus::Pending;
        self.detector.exec_task(&event.content, task, session).await
    }

    #[allow(clippy::too_many_lines)]
    async fn handle_resume(
        &self,
        event: &Event,
        intent: &mut Intent,
        session: Arc<AgentSessionApi>,
    ) -> Value {
        let Some(task) = intent.task.as_mut() else {
            return json!({ "status": "error", "message": "Task not found in intent" });
        };

        // Task status should already be INTERRUPTED.
        if task.status != TaskStatus::Interrupted {
            log::warn!("Resuming task with unexpected status: {:?}", task.status);
        }

        log::info!("Handling resume task: task_id={}", task.task_id);

        // Resolve the target workflow's interrupted component_id.
        let workflow_id = task.input.target_id.clone();
        let mut target_component_id = String::from("questioner"); // default

        if let Some(Value::Object(state_map)) = session.get_state("workflow_controller") {
            if !workflow_id.is_empty() {
                let state_key = workflow_id.replace('.', "_");
                if let Some(Value::Object(interrupted_tasks)) = state_map.get("interrupted_tasks") {
                    if let Some(Value::Object(info_map)) = interrupted_tasks.get(&state_key) {
                        if let Some(comp_id) = info_map.get("component_id") {
                            if !comp_id.is_null() {
                                target_component_id = value_to_string(comp_id);
                            }
                        }
                    }
                }
            }
        }

        log::info!(
            "Target workflow interrupted component_id: {}",
            target_component_id
        );

        // Build InteractiveInput for resume.
        let interactive_input: InteractiveInput =
            if let Some(provided) = event.content.interactive_input.as_ref() {
                log::info!("Provided InteractiveInput for resume");
                if !provided.user_inputs().is_empty() {
                    let provided_keys: Vec<&str> =
                        provided.user_inputs().keys().map(String::as_str).collect();
                    let matches = provided_keys.iter().any(|k| *k == target_component_id);
                    if !matches {
                        let user_value = provided
                            .user_inputs()
                            .values()
                            .next()
                            .cloned()
                            .unwrap_or(Value::Null);
                        log::info!(
                            "Component ID mismatch: provided={:?}, target={}. Remapping.",
                            provided_keys,
                            target_component_id
                        );
                        let mut ii = InteractiveInput::new();
                        let _ = ii.update(&target_component_id, user_value);
                        ii
                    } else {
                        provided.clone()
                    }
                } else {
                    provided.clone()
                }
            } else {
                let query_text = event.content.query_text();
                log::info!(
                    "Created InteractiveInput for resume: component_id={}, query={}",
                    target_component_id,
                    query_text
                );
                let mut ii = InteractiveInput::new();
                let _ = ii.update(&target_component_id, Value::String(query_text));
                ii
            };

        // Update task input arguments to the InteractiveInput.
        task.input.arguments = serde_json::to_value(&interactive_input).unwrap_or(Value::Null);

        self.detector.exec_task(&event.content, task, session).await
    }

    async fn handle_cancel(
        &self,
        _event: &Event,
        intent: &mut Intent,
        _session: Arc<AgentSessionApi>,
    ) -> Value {
        let Some(task) = intent.task.as_mut() else {
            return json!({ "status": "error", "message": "Task not found in intent" });
        };
        task.status = TaskStatus::Cancelled;
        json!({ "status": "cancelled", "task_id": task.task_id })
    }

    async fn handle_default_response(
        &self,
        _event: &Event,
        intent: Option<&Intent>,
        session: Arc<AgentSessionApi>,
    ) -> Value {
        let default_text = intent
            .and_then(|i| i.metadata.get("default_response_text"))
            .map(value_to_string)
            .unwrap_or_default();

        let payload = json!({ "response": default_text, "output": {} });
        let _ = session
            .write_stream(OutputSchema::new("workflow_final", 0, payload))
            .await;

        json!({
            "status": "default_response",
            "output": { "answer": default_text },
            "result_type": "answer"
        })
    }

    async fn handle_unknown_intent(&self, _event: &Event, _intent: Option<&Intent>) -> Value {
        json!({ "status": "error", "message": "Unknown intent type" })
    }
}

#[async_trait]
impl LegacyEventHandler for IntentDetectionController {
    async fn handle_event(&self, event: &Event, session: Arc<AgentSessionApi>) -> Value {
        let _conversation_id = event.source.conversation_id.clone();
        let intent = self.detector.intent_detection(event, session.clone()).await;
        let Some(mut intent) = intent else {
            return self.handle_unknown_intent(event, None).await;
        };
        match intent.intent_type {
            IntentType::ExecNewTask => self.handle_new_task(event, &mut intent, session).await,
            IntentType::ResumeTask => self.handle_resume(event, &mut intent, session).await,
            IntentType::CancelTask => self.handle_cancel(event, &mut intent, session).await,
            IntentType::DefaultResponse => {
                self.handle_default_response(event, Some(&intent), session)
                    .await
            }
            IntentType::Unknown => self.handle_unknown_intent(event, Some(&intent)).await,
        }
    }
}

/// Millis since epoch (java `System.currentTimeMillis()`).
fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Render a `Value` as a plain string (java `String.valueOf(Object)`).
fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::constants::TaskType;
    use serde_json::json;

    /// A mock detector that returns a canned intent per `marker` in the query.
    struct MockDetector;

    #[async_trait]
    impl LegacyIntentDetector for MockDetector {
        async fn intent_detection(
            &self,
            event: &Event,
            _session: Arc<AgentSessionApi>,
        ) -> Option<Intent> {
            let q = event.content.query_text();
            if q.is_empty() {
                return None;
            }
            let (intent_type, task) = if q.contains("cancel") {
                (IntentType::CancelTask, Some(make_task("t-cancel")))
            } else if q.contains("resume") {
                (
                    IntentType::ResumeTask,
                    Some(make_interrupted_task("t-resume", "wf.1")),
                )
            } else if q.contains("default") {
                (IntentType::DefaultResponse, None)
            } else if q.contains("unknown") {
                (IntentType::Unknown, None)
            } else {
                (IntentType::ExecNewTask, Some(make_task("t-new")))
            };
            let mut metadata = serde_json::Map::new();
            metadata.insert(
                "default_response_text".to_string(),
                Value::String("default-answer".into()),
            );
            Some(Intent {
                intent_type,
                task,
                metadata,
                ..Default::default()
            })
        }

        async fn exec_task(
            &self,
            _content: &EventContent,
            task: &mut Task,
            _session: Arc<AgentSessionApi>,
        ) -> Value {
            json!({ "executed": task.task_id, "status": format!("{:?}", task.status) })
        }

        async fn interrupt_task(&self, task: &mut Task, _session: Arc<AgentSessionApi>) -> Value {
            json!({ "interrupted": task.task_id })
        }
    }

    fn make_task(id: &str) -> Task {
        Task {
            task_id: id.into(),
            task_type: TaskType::Workflow,
            ..Default::default()
        }
    }

    fn make_interrupted_task(id: &str, target_id: &str) -> Task {
        Task {
            task_id: id.into(),
            task_type: TaskType::Workflow,
            status: TaskStatus::Interrupted,
            input: crate::controller::legacy::task::TaskInput {
                target_id: target_id.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn make_controller() -> Arc<IntentDetectionController> {
        IntentDetectionController::new(Value::Null, None, Arc::new(MockDetector), None)
    }

    #[tokio::test]
    async fn dispatch_exec_new_task() {
        let c = make_controller();
        let event = Event::create_user_event(
            Some(Value::String("build it".into())),
            "conv",
            None,
            serde_json::Map::new(),
        );
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let result = c.handle_event(&event, session).await;
        assert_eq!(result.get("executed"), Some(&Value::String("t-new".into())));
        assert_eq!(result.get("status"), Some(&Value::String("Pending".into())));
    }

    #[tokio::test]
    async fn dispatch_cancel_task() {
        let c = make_controller();
        let event = Event::create_user_event(
            Some(Value::String("please cancel".into())),
            "conv",
            None,
            serde_json::Map::new(),
        );
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let result = c.handle_event(&event, session).await;
        assert_eq!(
            result.get("status"),
            Some(&Value::String("cancelled".into()))
        );
        assert_eq!(
            result.get("task_id"),
            Some(&Value::String("t-cancel".into()))
        );
    }

    #[tokio::test]
    async fn dispatch_default_response() {
        let c = make_controller();
        let event = Event::create_user_event(
            Some(Value::String("default".into())),
            "conv",
            None,
            serde_json::Map::new(),
        );
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let result = c.handle_event(&event, session).await;
        assert_eq!(
            result.get("status"),
            Some(&Value::String("default_response".into()))
        );
        assert_eq!(
            result.get("output").unwrap().get("answer"),
            Some(&Value::String("default-answer".into()))
        );
        assert_eq!(
            result.get("result_type"),
            Some(&Value::String("answer".into()))
        );
    }

    #[tokio::test]
    async fn dispatch_unknown_intent_and_null_intent() {
        let c = make_controller();
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));

        let unknown = Event::create_user_event(
            Some(Value::String("unknown".into())),
            "conv",
            None,
            serde_json::Map::new(),
        );
        let result = c.handle_event(&unknown, session.clone()).await;
        assert_eq!(result.get("status"), Some(&Value::String("error".into())));

        let empty = Event::create_user_event(None, "conv", None, serde_json::Map::new());
        let result = c.handle_event(&empty, session).await;
        assert_eq!(
            result.get("message"),
            Some(&Value::String("Unknown intent type".into()))
        );
    }

    #[tokio::test]
    async fn dispatch_resume_remaps_component_id() {
        let c = make_controller();
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        // Seed workflow_controller state with an interrupted component_id.
        let mut state = serde_json::Map::new();
        let mut interrupted = serde_json::Map::new();
        let mut info = serde_json::Map::new();
        info.insert("component_id".into(), Value::String("real_comp".into()));
        interrupted.insert("wf_1".into(), Value::Object(info));
        state.insert("interrupted_tasks".into(), Value::Object(interrupted));
        let mut hm: HashMap<String, Value> = HashMap::new();
        hm.insert("workflow_controller".to_string(), Value::Object(state));
        session.update_state(hm);

        // Provided InteractiveInput with a mismatched key -> remapped to real_comp.
        let mut ii = InteractiveInput::new();
        ii.update("wrong_comp", Value::String("user-answer".into()))
            .unwrap();
        let mut content = crate::controller::legacy::event::EventContent::new();
        content.interactive_input = Some(ii);
        // Query "resume" routes the MockDetector to `ResumeTask` (real detection
        // would be LLM-driven; the mock keys off `query_text()`).
        content.query = Some("resume".into());
        let event = Event {
            content,
            ..Event::create_user_event(
                Some(Value::String("resume".into())),
                "conv",
                None,
                serde_json::Map::new(),
            )
        };

        let result = c.handle_event(&event, session).await;
        assert_eq!(
            result.get("executed"),
            Some(&Value::String("t-resume".into()))
        );
    }

    #[tokio::test]
    async fn invoke_routes_through_base_to_handler() {
        let c = make_controller();
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let result = c
            .invoke(
                &json!({"query": "build it", "conversation_id": "conv-1"}),
                session,
            )
            .await;
        assert_eq!(result.get("executed"), Some(&Value::String("t-new".into())));
    }

    #[tokio::test]
    async fn task_queue_register_and_cancel() {
        let q = TaskQueue::new();
        let handle = tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        });
        q.register_task("conv", make_task("t1"), handle, "target-1");
        assert!(q.has_running_task("conv"));
        let (task, target_id) = q.find_task("conv").unwrap();
        assert_eq!(task.task_id, "t1");
        assert_eq!(target_id, "target-1");
        assert!(q.cancel_running_task("conv"));
        // Give the abort a moment to land.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        q.unregister_task("conv");
        assert!(!q.has_running_task("conv"));
    }

    #[test]
    fn intent_type_serde_screaming_snake() {
        assert_eq!(
            serde_json::to_string(&IntentType::ExecNewTask).unwrap(),
            "\"EXEC_NEW_TASK\""
        );
        assert_eq!(
            serde_json::to_string(&IntentType::DefaultResponse).unwrap(),
            "\"DEFAULT_RESPONSE\""
        );
    }
}
