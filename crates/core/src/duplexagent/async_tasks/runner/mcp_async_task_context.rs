//! Context for driving an async MCP task lifecycle on a background task.
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.async.runner.McpAsyncTaskContext`.
//! Provides methods to trigger LLM continuation rounds, report progress, and
//! deliver the final result through the controller event system and the async
//! result sink.
//!
//! ## Java → Rust concurrency mapping
//!
//! - `static final Map LIVE_CONTEXTS = ConcurrentHashMap` → a process-wide
//!   singleton behind `OnceLock<RwLock<HashMap<String, Arc<McpAsyncTaskContext>>>>`
//!   (see [`live_contexts`]).
//! - `volatile Thread executorThread` + `Thread.interrupt()` →
//!   `Mutex<Option<JoinHandle<()>>>` + `JoinHandle::abort()` (matches the
//!   sunk scheduler chunk-2b pattern; java interrupt cancels the running
//!   tool body, rust `abort` cancels the spawned task).
//! - `AtomicBoolean cancelled` → `AtomicBool`.
//! - `Thread.sleep` → `tokio::time::sleep` (used by the runner, not here).
//! - Java's blocking `controller.stream(...)` returning `Iterator<Object>` →
//!   the async [`DuplexController::stream`] returning a
//!   [`ParallelControllerStream`] consumed via `next().await`.
//!
//! ## Drain semantics (faithful mapping)
//!
//! Java `drainStreamForAnswer` iterates `Iterator<Object>` whose elements are
//! `ControllerOutputChunk`, `OutputSchema`, or `AgentStreamEvent`. The rust
//! [`ParallelControllerStream::next`] unifies those into `ControllerOutputChunk`:
//! non-controller frames (`llm_output` / `answer` / `agent_stream_event`) become
//! a `processing` placeholder chunk carrying the frame payload as a single
//! `DataFrame::Json`. [`Self::drain_stream_for_answer`] inspects that JSON to
//! recover the streamed delta / agent-result text — the keys (`content`,
//! `output`, `result`, `text`, `type`) match the rust `OutputSchema` /
//! `AgentStreamEvent` wire shapes (see `session::stream` and
//! `duplexagent::stream::agent_stream_event`).

use std::collections::HashMap;
use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use serde_json::{Map, Value};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::data_frame::DataFrame;
use crate::controller::schema::event::{Event, EventType, InputEvent};
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
#[cfg(feature = "tools-mcp")]
use crate::duplexagent::async_tasks::input::mcp_pending_input_resume_guard;
#[cfg(feature = "tools-mcp")]
use crate::duplexagent::async_tasks::progress::mcp_async_task_poll_failures;
use crate::duplexagent::async_tasks::progress::mcp_async_task_progress_event_publisher as progress_publisher;
use crate::duplexagent::async_tasks::runner::mcp_async_task_prompt_builder as prompt_builder;
use crate::duplexagent::base::duplex_controller_api::DuplexControllerApi;
use crate::duplexagent::duplex_controller::{DuplexController, ParallelControllerStream};
use crate::duplexagent::schema::async_delegation_bridge::AsyncDelegationBridge;
use crate::duplexagent::schema::async_delegation_bridge_registry::default_registry as delegation_default_registry;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::models::message::BaseMessage;
use crate::session::agent_session::{SessionStreamRefRegistry, TaskScopedAgentSessionApi};
use crate::store::checkpoint::SessionSnapshot;

/// Metadata key carrying the correlation id on continuation `InputEvent`s.
pub const META_MCP_TASK_CORRELATION: &str = "mcp_task_correlation";
/// Metadata key carrying the originating async task id on continuation
/// `InputEvent`s.
pub const META_MCP_SOURCE_TASK: &str = "mcp_source_task";

/// Process-wide registry of live async MCP task contexts keyed by task id.
/// Used for cancellation (`POST /chat/async-cancel/{taskId}`) and task
/// lifecycle. Mirrors Java `static final Map LIVE_CONTEXTS`.
fn live_contexts() -> &'static RwLock<HashMap<String, Arc<McpAsyncTaskContext>>> {
    static LIVE: OnceLock<RwLock<HashMap<String, Arc<McpAsyncTaskContext>>>> = OnceLock::new();
    LIVE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Context for driving an async MCP task lifecycle on a background task.
/// Mirrors Java `McpAsyncTaskContext`.
pub struct McpAsyncTaskContext {
    agent_id: String,
    /// The delegate session the task publishes to. `None` mirrors Java's
    /// null-session contexts (a task launched without a session runs, but
    /// every publish / stream surface no-ops - see the null guards below).
    session: Option<Arc<TaskScopedAgentSessionApi>>,
    controller: Arc<DuplexController>,
    sink: Option<Arc<dyn McpAsyncTaskResultSink>>,
    prompt_config: McpAsyncTaskPromptConfig,
    /// The async task id. Mutable: rebound to the authoritative mcp server
    /// task id once `tools/call` returns it. Mirrors Java `taskId`.
    task_id: Mutex<Option<String>>,
    /// Set to true by [`cancel`](Self::cancel) — tool bodies should poll
    /// [`is_cancelled`](Self::is_cancelled).
    cancelled: AtomicBool,
    /// The background task running the tool body, captured for cancellation.
    /// Mirrors Java `volatile Thread executorThread`.
    executor_handle: Mutex<Option<JoinHandle<()>>>,
    delegation_bridge: Mutex<Option<AsyncDelegationBridge>>,
    pending_input_correlation_id: Mutex<Option<String>>,
}

impl McpAsyncTaskContext {
    /// Construct + register in `LIVE_CONTEXTS` + acquire the async session
    /// hold (stream ref pin). Mirrors Java 5/6-arg ctors (the 5-arg overload
    /// defaults `promptConfig` to `DEFAULT`).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        agent_id: String,
        session: Option<Arc<TaskScopedAgentSessionApi>>,
        controller: Arc<DuplexController>,
        task_id: Option<String>,
        sink: Option<Arc<dyn McpAsyncTaskResultSink>>,
        prompt_config: Option<McpAsyncTaskPromptConfig>,
    ) -> Arc<Self> {
        let ctx = Arc::new(Self {
            agent_id,
            session,
            controller,
            sink,
            prompt_config: prompt_config.unwrap_or_default(),
            task_id: Mutex::new(task_id.clone()),
            cancelled: AtomicBool::new(false),
            executor_handle: Mutex::new(None),
            delegation_bridge: Mutex::new(None),
            pending_input_correlation_id: Mutex::new(None),
        });
        // Java `if (taskId != null) LIVE_CONTEXTS.put(taskId, this)` — a
        // blank id still registers.
        if let Some(id) = task_id.as_deref() {
            live_contexts()
                .write()
                .expect("LIVE_CONTEXTS poisoned")
                .insert(id.to_string(), Arc::clone(&ctx));
        }
        ctx.acquire_async_session_hold();
        ctx
    }

    fn acquire_async_session_hold(&self) {
        if let Some(session) = self.session.as_ref() {
            SessionStreamRefRegistry::acquire(session.session_id());
        }
    }

    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }
    pub fn session(&self) -> Option<&Arc<TaskScopedAgentSessionApi>> {
        self.session.as_ref()
    }
    pub fn controller(&self) -> &Arc<DuplexController> {
        &self.controller
    }
    pub fn sink(&self) -> Option<&Arc<dyn McpAsyncTaskResultSink>> {
        self.sink.as_ref()
    }
    pub fn prompt_config(&self) -> &McpAsyncTaskPromptConfig {
        &self.prompt_config
    }

    /// The async task id (mirrors Java `getTaskId`). Returns an owned `String`
    /// because the field is behind a lock (java `taskId` is a plain volatile
    /// field; rust models rebound atomicity via a lock).
    pub async fn task_id(&self) -> Option<String> {
        self.task_id.lock().await.clone()
    }

    /// Rebind this context's authoritative task id. Called after the mcp
    /// server returns the real task id (the context is initially registered
    /// under a placeholder). Updates `LIVE_CONTEXTS` atomically and rewrites
    /// the delegation bridge's `mcp_task_id` when present. Mirrors Java
    /// `rebindTaskId`.
    pub async fn rebind_task_id(self: &Arc<Self>, new_task_id: Option<String>) {
        // Java stores the raw id (`newTaskId.equals(this.taskId)` guard only).
        let Some(new_id) = new_task_id else { return };
        let old_id = {
            let mut guard = self.task_id.lock().await;
            let old = guard.clone();
            if old.as_deref() == Some(new_id.as_str()) {
                return;
            }
            *guard = Some(new_id.clone());
            old
        };
        // Scope the `LIVE_CONTEXTS` write guard so it is provably dropped before
        // the async `delegation_bridge` lock below — the spawned runner future
        // must be `Send`, and `RwLockWriteGuard` is not `Send`.
        {
            let mut live = live_contexts().write().expect("LIVE_CONTEXTS poisoned");
            live.insert(new_id.clone(), Arc::clone(self));
            if let Some(old) = old_id.filter(|s| !s.is_empty()) {
                // Java's `remove(key, value)` conditional remove — only drop the
                // old entry when it still points at this context.
                let is_self = live
                    .get(&old)
                    .map(|entry| Arc::ptr_eq(entry, self))
                    .unwrap_or(false);
                if is_self {
                    live.remove(&old);
                }
            }
        }

        let mut bridge_guard = self.delegation_bridge.lock().await;
        if let Some(bridge) = bridge_guard.as_mut() {
            bridge.mcp_task_id = Some(new_id.clone());
            let updated = bridge.clone();
            delegation_default_registry().register(&updated);
        }
    }

    /// Bind a delegation bridge (and register it when this context has a task
    /// id). Mirrors Java `bindDelegationBridge`.
    pub async fn bind_delegation_bridge(self: &Arc<Self>, bridge: Option<AsyncDelegationBridge>) {
        let Some(bridge) = bridge else {
            *self.delegation_bridge.lock().await = None;
            return;
        };
        let task_id = self.task_id().await;
        if task_id.as_deref().map(|s| !s.is_empty()).unwrap_or(false) {
            delegation_default_registry().register(&bridge);
        }
        *self.delegation_bridge.lock().await = Some(bridge);
    }

    /// Rebind the live A2A task id after resume handoff so delegated progress
    /// settles on the current SA stream. Mirrors Java
    /// `refreshDelegationA2aTaskId`.
    pub async fn refresh_delegation_a2a_task_id(self: &Arc<Self>, a2a_task_id: Option<String>) {
        let Some(a2a) = a2a_task_id else { return };
        let a2a = a2a.trim().to_string();
        if a2a.is_empty() {
            return;
        }
        let mut guard = self.delegation_bridge.lock().await;
        let Some(bridge) = guard.as_mut() else {
            return;
        };
        if bridge.a2a_task_id.as_deref() == Some(a2a.as_str()) {
            return;
        }
        bridge.a2a_task_id = Some(a2a);
        if bridge
            .mcp_task_id
            .as_deref()
            .map(|s| s.is_empty())
            .unwrap_or(true)
        {
            bridge.mcp_task_id = self.task_id.lock().await.clone();
        }
        let updated = bridge.clone();
        delegation_default_registry().register(&updated);
    }

    pub async fn delegation_bridge(&self) -> Option<AsyncDelegationBridge> {
        self.delegation_bridge.lock().await.clone()
    }

    pub async fn is_delegated_mode(&self) -> bool {
        self.delegation_bridge
            .lock()
            .await
            .as_ref()
            .map(|b| b.is_delegated())
            .unwrap_or(false)
    }

    pub async fn mark_pending_input_correlation(&self, correlation_id: Option<String>) {
        *self.pending_input_correlation_id.lock().await = correlation_id;
    }

    pub async fn pending_input_correlation_id(&self) -> Option<String> {
        self.pending_input_correlation_id.lock().await.clone()
    }

    /// Look up a live async task context by task id (e.g. an mcp task id
    /// carried by an LLM "return to old task" call). Returns `None` when no
    /// live context is registered under that id or the context is cancelled.
    /// Mirrors Java `findLiveContext`.
    pub fn find_live_context(task_id: Option<&str>) -> Option<Arc<McpAsyncTaskContext>> {
        let id = task_id?.trim();
        if id.is_empty() {
            return None;
        }
        let ctx = live_contexts()
            .read()
            .expect("LIVE_CONTEXTS poisoned")
            .get(id)
            .cloned()?;
        if ctx.is_cancelled() {
            None
        } else {
            Some(ctx)
        }
    }

    /// Test helper — removes all live async MCP contexts. Mirrors Java
    /// `McpAsyncTaskContext.clearLiveContextsForTests` (`LIVE_CONTEXTS.clear()`).
    pub fn clear_live_contexts_for_tests() {
        live_contexts()
            .write()
            .expect("LIVE_CONTEXTS poisoned")
            .clear();
    }

    /// Whether any live, non-cancelled delegated context still points at
    /// `a2a_task_id` — used to defer A2A settle until nested handoffs from
    /// `continue_react` finish. Mirrors Java
    /// `McpAsyncTaskContext.hasLiveDelegatedTaskForA2a`.
    pub async fn has_live_delegated_task_for_a2a(a2a_task_id: &str) -> bool {
        let id = a2a_task_id.trim();
        if id.is_empty() {
            return false;
        }
        let snapshot: Vec<Arc<McpAsyncTaskContext>> = live_contexts()
            .read()
            .expect("LIVE_CONTEXTS poisoned")
            .values()
            .cloned()
            .collect();
        for ctx in snapshot {
            if ctx.is_cancelled() {
                continue;
            }
            if let Some(bridge) = ctx.delegation_bridge().await {
                if bridge.a2a_task_id.as_deref() == Some(id) {
                    return true;
                }
            }
        }
        false
    }

    // ==================== Cancellation ====================

    /// Bind the currently-running background task handle so
    /// [`cancel`](Self::cancel) can abort it. Called by the async execution
    /// wrapper on entry. Mirrors Java `bindExecutorThread`
    /// (`executorThread = Thread.currentThread()`); rust stores the spawned
    /// task's `JoinHandle` instead of the thread.
    pub async fn bind_executor_thread(&self, handle: JoinHandle<()>) {
        *self.executor_handle.lock().await = Some(handle);
    }

    /// @return `true` if this context has been cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Cancel this tool: flag it and abort the executor task. Tool bodies
    /// should cooperatively poll [`is_cancelled`](Self::is_cancelled) or react
    /// to task cancellation. Mirrors Java `cancel()` (CAS flag +
    /// `Thread.interrupt()`).
    pub async fn cancel(&self) {
        if self
            .cancelled
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            let task_id = self.task_id().await;
            log::info!(
                "[MCP-ASYNC-TASK] cancel taskId={}, sessionId={}",
                task_id.as_deref().unwrap_or("?"),
                self.session.as_ref().map(|s| s.session_id()).unwrap_or("?")
            );
            if let Some(handle) = self.executor_handle.lock().await.take() {
                handle.abort();
            }
        }
    }

    /// Look up a live async tool context by task id and cancel it.
    /// @return `true` if a live context was found and cancelled. Mirrors Java
    /// `cancelByTaskId`.
    pub async fn cancel_by_task_id(task_id: Option<&str>) -> bool {
        let Some(ctx) = Self::find_live_context(task_id) else {
            return false;
        };
        ctx.cancel().await;
        true
    }

    /// Remove this context from the live registry (called on
    /// completion/failure). Mirrors Java `unregister`.
    pub async fn unregister(self: &Arc<Self>) {
        let task_id = self.task_id().await;
        if let Some(id) = task_id.as_deref().filter(|s| !s.is_empty()) {
            let removed = {
                let mut live = live_contexts().write().expect("LIVE_CONTEXTS poisoned");
                let had = live
                    .get(id)
                    .map(|entry| Arc::ptr_eq(entry, self))
                    .unwrap_or(false);
                if had {
                    live.remove(id);
                }
                had
            };
            if removed {
                delegation_default_registry().remove(id);
            }
        }
        self.release_async_session_hold().await;
    }

    async fn release_async_session_hold(&self) {
        // No session was ever acquired -> nothing to release (java null-session
        // context; every session surface no-ops).
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let session_id = session.session_id();
        let remaining = SessionStreamRefRegistry::release(session_id);
        if remaining > 0 {
            return;
        }
        if !session.is_post_done() {
            log::debug!(
                "[MCP-ASYNC-TASK] last async session hold released sessionId={} (checkpoint flush deferred: post_run not done)",
                session_id
            );
            return;
        }
        // Mirror Java `McpAsyncTaskContext`: `if (remaining == 0)
        // taskSession.flushCheckpointIfIdle()`. Rust's task-scoped
        // `flush_checkpoint_if_idle` needs the message snapshot builder (duplex
        // checkpoints persist the ContextEngine message buffers — the
        // session-state `post_agent_execute` channel is single-agent only and
        // errors without a prior `pre_agent_execute` store). Reuse the same
        // fg+bg aggregation the execute pipeline / controller cleanup use.
        let context_engine = Arc::clone(self.controller.context_engine());
        let snapshot = {
            let ce = context_engine.lock().await;
            let mut messages: Vec<BaseMessage> = Vec::new();
            if let Some(fg) = ce.get_context(&session_id) {
                messages.extend_from_slice(fg.get_messages());
            }
            SessionSnapshot::from_messages(&messages)
        };
        let builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync> =
            Arc::new(move || snapshot.clone());
        if let Err(e) = session.flush_checkpoint_if_idle(builder).await {
            log::debug!(
                "[MCP-ASYNC-TASK] flushCheckpointIfIdle failed sessionId={}: {}",
                session_id,
                e
            );
        }
    }

    // ==================== LLM continuation ====================

    /// Trigger a new LLM round on the same session and block until the round
    /// completes, returning the assistant's answer text. Used by
    /// [`complete`](Self::complete) to phrase the terminal reply.
    /// Mirrors Java `requestLlmRound`.
    pub async fn request_llm_round(self: &Arc<Self>, prompt: &str) -> Result<String, BaseError> {
        let correlation_id = uuid::Uuid::new_v4().to_string();
        self.request_llm_round_internal(prompt, &correlation_id)
            .await
    }

    async fn request_llm_round_internal(
        self: &Arc<Self>,
        prompt: &str,
        correlation_id: &str,
    ) -> Result<String, BaseError> {
        // Java null-session context cannot run an LLM continuation round.
        let Some(session) = self.session.as_ref() else {
            return Err(build_error(
                StatusCode::ToolMcpExecutionError,
                "reason=async MCP task has no session, method=requestLlmRound",
            ));
        };
        let stream_was_closed = session.stream_emitter_is_closed();
        session.reopen_stream_if_needed();

        let input_data = vec![DataFrame::text(if prompt.is_empty() { "" } else { prompt })];
        let mut input_event = InputEvent {
            base: Event::new(EventType::Input),
            input_data,
        };
        let mut meta = input_event
            .base
            .metadata
            .as_ref()
            .and_then(|m| m.as_object().cloned())
            .unwrap_or_default();
        meta.insert(
            META_MCP_TASK_CORRELATION.to_string(),
            Value::String(correlation_id.to_string()),
        );
        let task_id = self.task_id().await;
        meta.insert(
            META_MCP_SOURCE_TASK.to_string(),
            Value::String(task_id.clone().unwrap_or_default()),
        );
        input_event.base.metadata = Some(Value::Object(meta));

        log::info!(
            "[MCP-ASYNC-TASK] requestLlmRound sessionId={}, taskId={}, correlationId={}, streamWasClosed={}",
            session.session_id(),
            task_id.as_deref().unwrap_or("?"),
            correlation_id,
            stream_was_closed
        );
        // Java `List.of(StreamMode.OUTPUT)` — OUTPUT only (agent-events off
        // on the LLM continuation round).
        let stream = Arc::clone(&self.controller)
            .stream(
                input_event,
                Arc::clone(session),
                Some(vec![crate::session::stream::StreamMode::Output]),
            )
            .await?;
        self.drain_stream_for_answer(stream).await
    }

    /// Deliver the final result of the MCP async task. Runs a final LLM round
    /// so the agent can phrase the conclusion, then publishes it via the
    /// sink. Mirrors Java `complete(Object, Boolean)`.
    pub async fn complete(
        self: &Arc<Self>,
        final_result: Option<&str>,
        pending_user_choice: Option<bool>,
    ) {
        let result_text = final_result.unwrap_or("").to_string();
        if self.is_delegated_mode().await {
            let mut map = Map::new();
            map.insert(
                "stage".into(),
                Value::String(RemoteDelegationProgressPayload::STAGE_COMPLETED.to_string()),
            );
            map.insert("message".into(), Value::String(result_text.clone()));
            if let Some(flag) = pending_user_choice {
                map.insert("pending_user_choice".into(), Value::Bool(flag));
            }
            self.publish_delegated_progress(map).await;
            let task_id = self.task_id().await;
            if let Some(id) = task_id.as_deref().filter(|s| !s.is_empty()) {
                delegation_default_registry().remove(id);
            }
            return;
        }
        // Forbid tool calls in the final phrasing round (the prompt template
        // instructs the LLM to reply directly); on any LLM-round error fall
        // back to the raw result text (java try/catch on RuntimeException).
        let Some(session_id) = self.session.as_ref().map(|s| s.session_id().to_string()) else {
            // Java null-session context: no frontend to deliver to.
            return;
        };
        let reply = self
            .request_llm_round(&prompt_builder::build_complete_prompt(
                &self.prompt_config,
                &result_text,
            ))
            .await
            .ok()
            .filter(|s| !s.trim().is_empty());
        if let Some(sink) = &self.sink {
            let to_publish = reply.unwrap_or_else(|| result_text.clone());
            sink.publish(
                &session_id,
                serde_json::json!({
                    "stage": "completed",
                    "message": to_publish,
                }),
            );
        }
    }

    /// Deliver a cancelled MCP async task. Runs a final LLM round so the
    /// agent can inform the user, then publishes via the sink
    /// (`stage=cancelled`). Mirrors Java `cancelled(String)`.
    pub async fn cancelled(self: &Arc<Self>, reason: Option<&str>) {
        #[cfg(feature = "tools-mcp")]
        mcp_pending_input_resume_guard::discard_pending_input(self).await;
        let reason_text = match reason {
            Some(r) if !r.trim().is_empty() => r.to_string(),
            _ => "MCP task cancelled".to_string(),
        };
        if self.is_delegated_mode().await {
            let mut map = Map::new();
            map.insert(
                "stage".into(),
                Value::String(RemoteDelegationProgressPayload::STAGE_CANCELLED.to_string()),
            );
            map.insert("message".into(), Value::String(reason_text.clone()));
            self.publish_delegated_progress(map).await;
            // Bridge removal deferred until McpTaskProgressNotifyRail completes
            // A2A settle (scheme 2).
            return;
        }
        let Some(session_id) = self.session.as_ref().map(|s| s.session_id().to_string()) else {
            return;
        };
        let reply = self
            .request_llm_round(&prompt_builder::build_cancelled_prompt(
                &self.prompt_config,
                &reason_text,
            ))
            .await
            .ok()
            .filter(|s| !s.trim().is_empty());
        if let Some(sink) = &self.sink {
            let to_publish = reply.unwrap_or_else(|| reason_text.clone());
            sink.publish(
                &session_id,
                serde_json::json!({
                    "stage": "cancelled",
                    "message": to_publish,
                }),
            );
        }
    }

    /// Deliver a failed MCP async task. In delegated mode runs a final DA
    /// progress round (`stage=failed`) that settles A2A to SA with a terminal
    /// error answer. Mirrors Java `failed(String)`.
    pub async fn failed(self: &Arc<Self>, reason: Option<&str>) {
        let reason_text = match reason {
            Some(r) if !r.trim().is_empty() => r.to_string(),
            _ => "MCP task failed".to_string(),
        };
        if self.is_delegated_mode().await {
            let mut map = Map::new();
            map.insert(
                "stage".into(),
                Value::String(RemoteDelegationProgressPayload::STAGE_FAILED.to_string()),
            );
            map.insert("message".into(), Value::String(reason_text.clone()));
            self.publish_delegated_progress(map).await;
            let task_id = self.task_id().await;
            if let Some(id) = task_id.as_deref().filter(|s| !s.is_empty()) {
                delegation_default_registry().remove(id);
            }
            return;
        }
        let Some(session_id) = self.session.as_ref().map(|s| s.session_id().to_string()) else {
            return;
        };
        let reply = self
            .request_llm_round(&prompt_builder::build_failed_prompt(
                &self.prompt_config,
                &reason_text,
            ))
            .await
            .ok()
            .filter(|s| !s.trim().is_empty());
        if let Some(sink) = &self.sink {
            let to_publish = reply.unwrap_or_else(|| reason_text.clone());
            sink.publish(
                &session_id,
                serde_json::json!({
                    "stage": "failed",
                    "message": to_publish,
                }),
            );
        }
    }

    /// Report intermediate progress to the frontend via the sink. Mirrors
    /// Java `reportProgress(Object)`.
    pub async fn report_progress(self: &Arc<Self>, progress: Value) {
        if self.is_delegated_mode().await {
            if let Value::Object(raw_map) = progress {
                self.publish_delegated_progress(raw_map).await;
            }
            return;
        }
        let Some(sink) = &self.sink else { return };
        let Some(session_id) = self.session.as_ref().map(|s| s.session_id()) else {
            return;
        };
        sink.publish(session_id, progress);
    }

    async fn publish_delegated_progress(self: &Arc<Self>, raw_map: Map<String, Value>) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let bridge = self.delegation_bridge().await;
        let Some(bridge) = bridge.as_ref() else {
            return;
        };
        let mut enriched = Map::new();
        for (k, v) in raw_map.iter() {
            enriched.insert(k.clone(), v.clone());
        }
        // Java `putIfAbsent("sessionId", bridge.getSaSessionId())` — the
        // SA session id goes under the java `sessionId` wire key.
        if !enriched.contains_key("sessionId") {
            enriched.insert(
                "sessionId".into(),
                bridge
                    .sa_session_id
                    .clone()
                    .map(Value::String)
                    .unwrap_or(Value::Null),
            );
        }
        if !enriched.contains_key("source_agent") {
            enriched.insert(
                "source_agent".into(),
                bridge
                    .remote_agent_id
                    .clone()
                    .map(Value::String)
                    .unwrap_or(Value::Null),
            );
        }
        let stage = string_or_none(enriched.get("stage"));
        let a2a_task_id = self.resolve_latest_a2a_task_id().await;
        if let Some(a2a) = &a2a_task_id {
            enriched.insert("a2a_task_id".into(), Value::String(a2a.clone()));
        }
        if !enriched.contains_key("mcp_task_id") {
            let task_id = self.task_id().await;
            enriched.insert(
                "mcp_task_id".into(),
                task_id.map(Value::String).unwrap_or(Value::Null),
            );
        }
        let Some(payload) = McpAsyncTaskProgressPayload::from_progress_map(&enriched) else {
            log::warn!(
                "[MCP-ASYNC-TASK] skip delegated progress publish: invalid payload stage={:?}",
                stage
            );
            return;
        };
        progress_publisher::publish(
            self.controller.as_ref() as &dyn DuplexControllerApi,
            session,
            &payload,
        );
    }

    async fn resolve_latest_a2a_task_id(self: &Arc<Self>) -> Option<String> {
        let task_id = self.task_id().await;
        if let Some(id) = task_id.as_deref().filter(|s| !s.is_empty()) {
            let from_registry = delegation_default_registry().get_by_mcp_task_id(id);
            if let Some(b) = from_registry {
                if let Some(a2a) = b.a2a_task_id.as_deref().filter(|s| !s.is_empty()) {
                    return Some(a2a.to_string());
                }
            }
        }
        if let Some(b) = self.delegation_bridge().await {
            if let Some(a2a) = b.a2a_task_id.as_deref().filter(|s| !s.is_empty()) {
                return Some(a2a.to_string());
            }
        }
        None
    }

    /// Report a failure to the frontend via the sink. Mirrors Java
    /// `fail(Throwable)`.
    ///
    /// Java's `fail(Throwable)` accepts any throwable; Rust narrows the
    /// parameter to `BaseError` — the only error carrier in the core layer
    /// (the sink's `publish_error` takes a `&BaseError`, and the runner — the
    /// sole caller — produces `BaseError`s exclusively). This is also
    /// sandbox-safe: this method runs from a `tokio::spawn`ed background task
    /// whose future must be `Send`, and a `&dyn Error` is not `Send` (it may
    /// wrap a non-`Send` source), so holding it across an `await` would make
    /// the future non-`Send`. `BaseError: Send + Sync` avoids that. The
    /// generic-cause-chain walk (java `getCause`) is still delegated to
    /// [`mcp_async_task_poll_failures::resolve_message`] by upcasting
    /// `&BaseError` to `&dyn Error` at the (synchronous) call site.
    pub async fn fail(self: &Arc<Self>, error: Option<&BaseError>) {
        #[cfg(feature = "tools-mcp")]
        mcp_pending_input_resume_guard::discard_pending_input(self).await;
        let delegated = self.is_delegated_mode().await;
        if delegated {
            // Upcast to `&dyn Error` only for the synchronous `resolve_message`
            // call (no await holds the borrowed trait object).
            let dyn_err: Option<&(dyn Error + 'static)> =
                error.map(|e| e as &(dyn Error + 'static));
            #[cfg(feature = "tools-mcp")]
            let reason = mcp_async_task_poll_failures::resolve_message(dyn_err);
            #[cfg(not(feature = "tools-mcp"))]
            let reason = dyn_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "MCP async task failed".to_string());
            self.failed(Some(&reason)).await;
            return;
        }
        let err = error
            .map(|e| build_error(StatusCode::Error, &e.to_string()))
            .unwrap_or_else(|| build_error(StatusCode::Error, "MCP async task failed"));
        let Some(sink) = &self.sink else { return };
        let Some(session_id) = self.session.as_ref().map(|s| s.session_id()) else {
            return;
        };
        sink.publish_error(session_id, &err);
    }

    // ==================== Internal: stream drain ====================

    /// Consume the controller stream until the `ALL_TASKS_PROCESSED` sentinel
    /// (skipped by `ParallelControllerStream` on the parallel path) or the
    /// terminal chunk, accumulating the answer text. Mirrors Java
    /// `drainStreamForAnswer`.
    ///
    /// The answer may arrive in two forms:
    /// - `llm_output` / `answer` `OutputSchema` deltas (streamed token chunks
    ///   with `content`/`result_type=answer`) — concatenated.
    /// - `task_completion` `ControllerOutputChunk` carrying the full `output`
    ///   when the answer wasn't streamed.
    /// Streaming deltas take precedence; if any were captured we return them
    /// and ignore the (possibly omitted) completion output.
    async fn drain_stream_for_answer(
        self: &Arc<Self>,
        mut stream: ParallelControllerStream,
    ) -> Result<String, BaseError> {
        let mut streamed = String::new();
        let mut completion_output: Option<String> = None;
        let mut chunk_count: u32 = 0;
        loop {
            let next = stream.next().await?;
            let Some(chunk) = next else {
                // Stream ended (END_FRAME / channel close) — finish_stream ran.
                break;
            };
            chunk_count += 1;
            let payload_type = &chunk.controller_payload.type_;
            // Non-controller frames are wrapped as a `processing` placeholder
            // chunk carrying the frame payload as a single `DataFrame::Json`.
            // ALL_TASKS_PROCESSED is suppressed on the parallel path (never
            // surfaced here); for parity, treat an explicit one as a break.
            if payload_type == ControllerOutputPayload::ALL_TASKS_PROCESSED {
                log::debug!(
                    "[MCP-ASYNC-DRAIN] chunk#{} ALL_TASKS_PROCESSED, breaking",
                    chunk_count
                );
                break;
            }
            if payload_type == "task_completion"
                || payload_type == "task_interaction"
                || payload_type == "task_failed"
            {
                let text = Self::extract_answer_text(&chunk);
                if let Some(t) = text.filter(|s| !s.trim().is_empty()) {
                    if completion_output.is_none() {
                        log::debug!(
                            "[MCP-ASYNC-DRAIN] chunk#{} captured completionOutput len={}",
                            chunk_count,
                            t.len()
                        );
                        completion_output = Some(t);
                    }
                }
                continue;
            }
            // `processing` placeholder: inspect the JSON payload for a
            // streamed delta or an agent-stream-event text block.
            for frame in &chunk.controller_payload.data {
                if let Some(json) = frame_json_value(frame) {
                    // Agent-stream-event? (`type` field = SCREAMING_SNAKE)
                    if let Some(event_type) = json.get("type").and_then(Value::as_str) {
                        if event_type == "TEXT_BLOCK_DELTA" {
                            if let Some(text) = json
                                .get("payload")
                                .and_then(|p| p.get("text"))
                                .and_then(Value::as_str)
                                .filter(|s| !s.trim().is_empty())
                            {
                                streamed.push_str(text);
                                log::debug!(
                                    "[MCP-ASYNC-DRAIN] chunk#{} TEXT_BLOCK_DELTA appended len={}",
                                    chunk_count,
                                    text.len()
                                );
                            }
                            continue;
                        }
                        if event_type == "AGENT_RESULT" && completion_output.is_none() {
                            if let Some(text) = extract_agent_result_text_from_event(json) {
                                if !text.trim().is_empty() {
                                    completion_output = Some(text);
                                }
                            }
                            continue;
                        }
                    }
                    // llm_output / answer frame?
                    let schema_type = json.get("type").and_then(Value::as_str).unwrap_or("");
                    if schema_type == "llm_output" || schema_type == "answer" {
                        if let Some(delta) = extract_llm_output_delta(json) {
                            if !delta.trim().is_empty() {
                                streamed.push_str(&delta);
                                log::debug!(
                                    "[MCP-ASYNC-DRAIN] chunk#{} appended delta len={}",
                                    chunk_count,
                                    delta.len()
                                );
                            }
                        }
                    }
                }
            }
        }
        log::debug!(
            "[MCP-ASYNC-DRAIN] total chunks={}, streamedLen={}, completionLen={}",
            chunk_count,
            streamed.len(),
            completion_output.as_ref().map(|s| s.len()).unwrap_or(0)
        );
        if !streamed.is_empty() {
            return Ok(streamed);
        }
        Ok(completion_output.unwrap_or_default())
    }

    /// Extract answer text from a `task_completion` chunk (mirrors Java
    /// `extractAnswerText`). Looks at `Json` frames' `output`/`content` and
    /// `Text` frames.
    fn extract_answer_text(chunk: &ControllerOutputChunk) -> Option<String> {
        let payload = &chunk.controller_payload;
        if payload.type_ != EventType::TaskCompletion.as_str() {
            return None;
        }
        for frame in &payload.data {
            if let DataFrame::Json { data: json } = frame {
                if let Some(obj) = json.as_object() {
                    for key in ["output", "content"] {
                        if let Some(v) = obj.get(key).filter(|v| !is_blank_value(v)) {
                            return Some(value_to_string(v));
                        }
                    }
                }
            }
            if let DataFrame::Text { text } = frame {
                if !text.trim().is_empty() {
                    return Some(text.clone());
                }
            }
        }
        None
    }
}

fn frame_json_value(frame: &DataFrame) -> Option<&Value> {
    match frame {
        DataFrame::Json { data } => Some(data),
        _ => None,
    }
}

/// Mirrors Java `extractLlmOutputDelta`. `json` is the `OutputSchema` payload
/// (`{ type, content, result_type }` or `{ type, output, result_type }`).
fn extract_llm_output_delta(json: &Value) -> Option<String> {
    let payload = json.as_object()?;
    let content = payload.get("content").filter(|v| !is_blank_value(v));
    if let Some(v) = content {
        return Some(value_to_string(v));
    }
    payload
        .get("output")
        .filter(|v| !is_blank_value(v))
        .map(value_to_string)
}

/// Mirrors Java `extractAgentResultText`. `json` is the `AgentStreamEvent`
/// wire map (`{ type, reply_id, payload: { result: {...} } }`).
fn extract_agent_result_text_from_event(json: &Value) -> Option<String> {
    let result = json
        .get("payload")
        .and_then(|p| p.get("result"))
        .or_else(|| json.get("result"))?;
    if let Some(map) = result.as_object() {
        for key in ["output", "response", "content", "text"] {
            if let Some(v) = map.get(key).filter(|v| !is_blank_value(v)) {
                return Some(value_to_string(v));
            }
        }
    }
    result
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
}

fn is_blank_value(v: &Value) -> bool {
    match v {
        Value::String(s) => s.trim().is_empty(),
        Value::Null => true,
        _ => false,
    }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}

fn string_or_none(v: Option<&Value>) -> Option<String> {
    let s = v.and_then(Value::as_str)?;
    if s.trim().is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

impl std::fmt::Debug for McpAsyncTaskContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpAsyncTaskContext")
            .field("agentId", &self.agent_id)
            .field(
                "sessionId",
                &self.session.as_ref().map(|s| s.session_id().to_string()),
            )
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::context_engine_config::ContextEngineConfig;
    use crate::context::context_engine::ContextEngine;
    use crate::controller::config::ControllerConfig;
    use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
    use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
    use crate::duplexagent::duplex_controller::DuplexController;
    use crate::session::agent_session::{AgentSessionApi, TaskScopedAgentSessionApi};
    use crate::agent_base::ability::AbilityManager;
    use crate::agent_base::agent_card::AgentCard;
    use std::sync::Mutex as StdMutex;

    async fn make_controller() -> DuplexController {
        DuplexController::new(
            AgentCard::new("duplex-ctx", "Duplex", "ctx test"),
            DuplexControllerConfig::new(ControllerConfig::default()),
            Arc::new(DuplexAbilityManager::new()),
            ContextEngine::new(ContextEngineConfig::default()),
        )
        .await
    }

    fn cockpit(session_id: &str) -> Arc<TaskScopedAgentSessionApi> {
        Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some(session_id)),
        )))
    }

    /// `new()` registers in `LIVE_CONTEXTS` and acquires a stream ref pin;
    /// `unregister()` removes both.
    #[tokio::test]
    async fn new_registers_and_pins_ref_unregister_releases() {
        SessionStreamRefRegistry::clear();
        let ctrl = Arc::new(make_controller().await);
        let session = cockpit("ctx-sid-1");
        let task_id = "task-001";

        let ctx = McpAsyncTaskContext::new(
            "agent-1".into(),
            Some(session),
            ctrl,
            Some(task_id.into()),
            None,
            None,
        );
        // LIVE_CONTEXTS registered + stream ref pinned.
        assert!(McpAsyncTaskContext::find_live_context(Some(task_id)).is_some());
        assert_eq!(
            SessionStreamRefRegistry::get_ref_count("ctx-sid-1"),
            1,
            "ctor acquires one stream ref"
        );

        ctx.unregister().await;
        // Unregistered → not findable, ref released.
        assert!(McpAsyncTaskContext::find_live_context(Some(task_id)).is_none());
        assert_eq!(
            SessionStreamRefRegistry::get_ref_count("ctx-sid-1"),
            0,
            "unregister releases the ref"
        );
    }

    /// `find_live_context` returns `None` for a cancelled context.
    #[tokio::test]
    async fn find_live_context_skips_cancelled() {
        SessionStreamRefRegistry::clear();
        let ctrl = Arc::new(make_controller().await);
        let session = cockpit("ctx-sid-2");
        let task_id = "task-002";
        let ctx = McpAsyncTaskContext::new(
            "agent-2".into(),
            Some(session),
            ctrl,
            Some(task_id.into()),
            None,
            None,
        );
        assert!(McpAsyncTaskContext::find_live_context(Some(task_id)).is_some());
        ctx.cancel().await;
        assert!(ctx.is_cancelled());
        assert!(McpAsyncTaskContext::find_live_context(Some(task_id)).is_none());
        ctx.unregister().await;
    }

    /// `cancel_by_task_id` returns `true` when found, `false` otherwise.
    #[tokio::test]
    async fn cancel_by_task_id_found_and_missing() {
        SessionStreamRefRegistry::clear();
        let ctrl = Arc::new(make_controller().await);
        let session = cockpit("ctx-sid-3");
        let task_id = "task-003";
        let ctx = McpAsyncTaskContext::new(
            "agent-3".into(),
            Some(session),
            ctrl,
            Some(task_id.into()),
            None,
            None,
        );
        assert!(
            McpAsyncTaskContext::cancel_by_task_id(Some(task_id)).await,
            "found + cancelled"
        );
        assert!(ctx.is_cancelled());
        assert!(
            !McpAsyncTaskContext::cancel_by_task_id(Some("nope")).await,
            "missing task id"
        );
        ctx.unregister().await;
    }

    /// `rebind_task_id` moves the LIVE_CONTEXTS entry from the placeholder to
    /// the authoritative id, and rewrites the bridge's mcp_task_id.
    #[tokio::test]
    async fn rebind_task_id_moves_registry_and_rewrites_bridge() {
        SessionStreamRefRegistry::clear();
        let ctrl = Arc::new(make_controller().await);
        let session = cockpit("ctx-sid-4");
        let placeholder = "task-placeholder-4";
        let ctx = McpAsyncTaskContext::new(
            "agent-4".into(),
            Some(session),
            ctrl,
            Some(placeholder.into()),
            None,
            None,
        );
        // Bind a delegation bridge keyed under the placeholder's mcp_task_id.
        let bridge = AsyncDelegationBridge {
            sa_session_id: Some("sa".into()),
            delegate_session_id: Some("ds".into()),
            mcp_task_id: Some(placeholder.into()),
            ..Default::default()
        };
        ctx.bind_delegation_bridge(Some(bridge)).await;

        // Rebind to the authoritative id.
        ctx.rebind_task_id(Some("task-real-4".into())).await;
        assert!(
            McpAsyncTaskContext::find_live_context(Some("task-real-4")).is_some(),
            "rebind registers under the new id"
        );
        assert!(
            McpAsyncTaskContext::find_live_context(Some(placeholder)).is_none(),
            "rebind drops the old placeholder entry"
        );
        // The bridge's mcp_task_id is rewritten + re-registered. Note: like
        // Java's `rebindTaskId` (which only `register`s under the new id), the
        // old placeholder mcp_task_id entry is NOT removed from the registry —
        // it is stale until a terminal `remove(taskId)` (complete/unregister)
        // cleans it. So we assert the NEW entry is registered + correct, and
        // leave the stale old entry to be cleaned by `unregister` below.
        let registered = delegation_default_registry().get_by_mcp_task_id("task-real-4");
        assert!(
            registered.is_some(),
            "bridge re-registered under the new mcp_task_id"
        );
        assert_eq!(
            registered.unwrap().mcp_task_id.as_deref(),
            Some("task-real-4")
        );

        // Cleanup so the registry doesn't leak across tests.
        delegation_default_registry().remove("task-real-4");
        delegation_default_registry().remove(placeholder);
        ctx.unregister().await;
    }

    /// `is_delegated_mode` is true only when the bridge has both sa + delegate
    /// session ids.
    #[tokio::test]
    async fn is_delegated_mode_requires_bridge_with_both_ids() {
        SessionStreamRefRegistry::clear();
        let ctrl = Arc::new(make_controller().await);
        let session = cockpit("ctx-sid-5");
        let task_id = "task-005";
        let ctx = McpAsyncTaskContext::new(
            "agent-5".into(),
            Some(session),
            ctrl,
            Some(task_id.into()),
            None,
            None,
        );
        assert!(!ctx.is_delegated_mode().await);

        // Incomplete bridge (only sa).
        let partial = AsyncDelegationBridge {
            sa_session_id: Some("sa".into()),
            ..Default::default()
        };
        ctx.bind_delegation_bridge(Some(partial)).await;
        assert!(!ctx.is_delegated_mode().await);

        // Complete bridge.
        let full = AsyncDelegationBridge {
            sa_session_id: Some("sa".into()),
            delegate_session_id: Some("ds".into()),
            mcp_task_id: Some(task_id.into()),
            ..Default::default()
        };
        ctx.bind_delegation_bridge(Some(full)).await;
        assert!(ctx.is_delegated_mode().await);

        delegation_default_registry().remove(task_id);
        ctx.unregister().await;
    }

    /// A recording sink captures `publish` calls — verifies the non-delegated
    /// terminal methods publish the expected stage/message when the LLM round
    /// yields a reply. The live `controller.stream()` path is exercised by the
    /// stream-seam tests (Step 1); here we only assert the stage/message
    /// payload shape via a sink that records `publish`.
    ///
    /// NOTE: `complete`/`cancelled`/`failed` invoke `requestLlmRound`, which
    /// blocks on a live parallel stream. A controller whose event handler does
    /// not write terminal frames would hang `drainStreamForAnswer` forever, so
    /// this terminal-path behavior is covered by the extract-helper unit tests
    /// (the stage/message map shape is trivial and mapped 1:1 from Java) plus
    /// the stream-seam integration. We do NOT spawn a live LLM round here.

    // ---- extract helper unit tests (pure, no controller) ----

    #[test]
    fn extract_llm_output_delta_from_content_or_output() {
        let content =
            serde_json::json!({"type":"llm_output","content":"hello","result_type":"answer"});
        assert_eq!(extract_llm_output_delta(&content).as_deref(), Some("hello"));

        let output = serde_json::json!({"type":"answer","output":"world","result_type":"answer"});
        assert_eq!(extract_llm_output_delta(&output).as_deref(), Some("world"));

        let blank = serde_json::json!({"type":"llm_output","content":"  ","result_type":"answer"});
        assert!(extract_llm_output_delta(&blank).is_none());

        let other = serde_json::json!({"type":"tool_call","tool_name":"x"});
        assert!(extract_llm_output_delta(&other).is_none());
    }

    #[test]
    fn extract_agent_result_text_from_event_map_or_scalar() {
        // result is a map with `output`.
        let event = serde_json::json!({
            "type": "AGENT_RESULT",
            "reply_id": "r1",
            "payload": { "result": { "output": "final-answer" } }
        });
        assert_eq!(
            extract_agent_result_text_from_event(&event).as_deref(),
            Some("final-answer")
        );
        // result is a scalar string.
        let event2 = serde_json::json!({
            "type": "AGENT_RESULT",
            "payload": { "result": "scalar" }
        });
        assert_eq!(
            extract_agent_result_text_from_event(&event2).as_deref(),
            Some("scalar")
        );
        // missing result.
        let event3 = serde_json::json!({"type": "AGENT_RESULT", "payload": {}});
        assert!(extract_agent_result_text_from_event(&event3).is_none());
    }

    #[test]
    fn extract_answer_text_from_task_completion_chunk() {
        // Json frame with `output`.
        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::task_completion(vec![DataFrame::json(
                serde_json::json!({"output": "the-answer"}),
            )]),
        );
        assert_eq!(
            McpAsyncTaskContext::extract_answer_text(&chunk).as_deref(),
            Some("the-answer")
        );

        // Text frame.
        let chunk2 = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::task_completion(vec![DataFrame::text("plain-text")]),
        );
        assert_eq!(
            McpAsyncTaskContext::extract_answer_text(&chunk2).as_deref(),
            Some("plain-text")
        );

        // Non-task_completion type → None.
        let chunk3 =
            ControllerOutputChunk::new(0, ControllerOutputPayload::all_tasks_processed("done"));
        assert!(McpAsyncTaskContext::extract_answer_text(&chunk3).is_none());
    }
}
