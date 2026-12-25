//! ReAct task executor - sinks Java `ReActTaskExecutor`.
//!
//! Executes `react` tasks by delegating to [`ReactLoop`]. Mirrors Java
//! `com.openjiuwen.core.duplexagent.react.ReActTaskExecutor`.
//!
//! Port notes (faithful deferrals, "trait-before-impl"):
//!
//! - Java `extends TaskExecutor` (abstract `executeAbility(taskId,
//!   AgentSessionApi)`). The rust `TaskExecutor` trait seam diverged (the base
//!   `task_scheduler` invokes `execute_ability(&self, task_id, &mut Session)`,
//!   not `AgentSessionApi`); unifying that seam is coupled to the
//!   `DuplexTaskScheduler` sink. Until then this is an inherent async method
//!   (`execute_ability`), wired when the duplex scheduler sinks.
//!
//! - Java `runFromPending` (resume from a concurrent `LlmPendingResult`) is dead
//!   on the JNI/Java executor path: tasks round-trip through the TaskManager JSON
//!   boundary and the typed pending object is lost. On the rust-native path,
//!   `RoutingEventHandler` stashes the live pending in
//!   [`llm_pending_task_registry`](crate::duplexagent::matcher::coordinator::llm_pending_task_registry)
//!   at task creation; `execute_ability` consumes it and calls
//!   [`ReactLoop::run_from_pending`](ReactLoop::run_from_pending).
//!
//! - Java `asBaseAgent(ownerAgent)` THROWS when the host is not a `BaseAgent`.
//!   The rust `ReactLoop::run` takes `Option<&dyn AgentRef>` and resolves the
//!   before-invoke rail via `AgentRef::as_base_agent()` (default `None`). Until
//!   `DuplexReActAgent` sinks (overriding `as_agent_ref`/`as_base_agent` to
//!   `Some(self)`), the host returns `None` and the react loop runs without
//!   before-invoke rails - faithful to the deferral.
//!
//! - Java `TaskScopedAgentSessionApi.reopenStreamIfNeeded(session)` (mcp async
//!   branch) is sunk: the mcp branch calls
//!   `session.get_inner().reopen_stream_if_needed()` (mirrors the java call).
//!
//! - Java `BackgroundDelegationResultPublisher.publishCompletion(abilityManager,
//!   ...)` resolves the sink via `abilityManager instanceof
//!   McpAsyncTaskResultSinkSource`. Core `AbilityManager` does NOT impl that
//!   interface (only a demo-layer subclass does), so the sink is `None` in core
//!   and `publish_completion` is a no-op - matching Java's `if (sink == null)
//!   return`.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use serde_json::{json, Map, Value};
use tokio::sync::Mutex;

use async_trait::async_trait;

use crate::context::context_engine::ContextEngine;
use crate::controller::modules::task_executor::CancelCheckResult;
use crate::controller::modules::task_executor::PauseCheckResult;
use crate::controller::modules::task_executor::TaskExecutorDependencies;
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::data_frame::DataFrame;
use crate::controller::task::{Task, TaskFilter};
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::async_tasks::progress::mcp_async_task_progress_holder::McpAsyncTaskProgressHolder;
use crate::duplexagent::base::duplex_host_agent::DuplexHostAgent;
use crate::duplexagent::base::ua_turn_seq_support;
use crate::duplexagent::delegation::background_delegation_result_publisher::BackgroundDelegationResultPublisher;
use crate::duplexagent::delegation::remote_delegation_mcp_task_lifecycle_registry as remote_mcp_lifecycle;
use crate::duplexagent::matcher::coordinator::llm_pending_task_registry;
use crate::duplexagent::react::react_loop::{ReactLoop, REACT_LLM_OUTPUT_STREAMED};
use crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::deferred_a2a_handoff_settle as deferred_a2a_settle;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::duplexagent::stream::agent_stream_session_support as stream_support;
use crate::session::agent_session::{AgentSessionApi, TaskScopedAgentSessionApi};
use crate::agent_base::ability::AbilityManager;

/// Executes `react` tasks via [`ReactLoop`]. Mirrors Java
/// `ReActTaskExecutor extends TaskExecutor`.
pub struct ReActTaskExecutor {
    react_loop: Arc<ReactLoop>,
    /// Weak back-ref to the host agent. Java holds a strong `ownerAgent` ref
    /// (GC'd cycle: agent -> controller -> scheduler -> executor -> agent). Rust
    /// `Arc` cycles leak, so the back-ref is `Weak`: the agent owns the executor
    /// (via the controller/scheduler), and the executor upgrades on each
    /// execution. If the agent is dropped mid-task the upgrade yields `None` and
    /// the task errors out (the host is gone). Constructed from a strong
    /// `Arc<dyn DuplexHostAgent>` (downgraded in [`new`]) so callers/tests can
    /// pass a strong ref unchanged.
    owner_agent: Weak<dyn DuplexHostAgent>,
    task_manager: Arc<AsyncTaskManager>,
    context_engine: Arc<Mutex<ContextEngine>>,
}

impl ReActTaskExecutor {
    /// Task type handled by this executor - mirrors Java `TASK_TYPE = "react"`.
    pub const TASK_TYPE: &'static str = "react";

    /// Construct from task-executor deps + the react loop + host agent. Mirrors
    /// Java `ReActTaskExecutor(deps, reactLoop, ownerAgent)`; only `task_manager`
    /// and `context_engine` are read from `deps` (the ability manager comes from
    /// the host agent, shadowing `deps.ability_manager` as in Java). The strong
    /// `owner_agent` is downgraded to a [`Weak`] back-ref (cycle break - see
    /// [`ReActTaskExecutor::owner_agent`]).
    pub fn new(
        deps: TaskExecutorDependencies,
        react_loop: Arc<ReactLoop>,
        owner_agent: Arc<dyn DuplexHostAgent>,
    ) -> Self {
        Self {
            react_loop,
            owner_agent: Arc::downgrade(&owner_agent),
            task_manager: deps.task_manager,
            context_engine: deps.context_engine,
        }
    }

    /// Execute the `react` task. Mirrors Java
    /// `executeAbility(taskId, AgentSessionApi) -> Iterator<ControllerOutputChunk>`.
    /// Receives TaskScoped so OUTPUT `writeStream` routes by `current_task_id`.
    pub async fn execute_ability(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<Vec<ControllerOutputChunk>, String> {
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .map_err(|e| format!("Task lookup failed for {task_id}: {e}"))?;
        let task = tasks
            .into_iter()
            .next()
            .ok_or_else(|| format!("Task not found: {task_id}"))?;

        let user_input = extract_task_inputs(&task)?;
        let pending = llm_pending_task_registry::take(task_id).await;
        // ability_manager / agent_tag are resolved from the host agent inside the
        // task scope below (the host owns the ability manager; the deps' ability
        // manager is shadowed, as in Java).

        log::info!(
            "[EXECUTOR] start sessionId={}, executorType={}, taskId={}, pending={}",
            session.session_id(),
            Self::TASK_TYPE,
            task_id,
            pending.is_some(),
        );

        let ua_turn_seq = ua_turn_seq_support::resolve_ua_turn_seq_task(&task);
        let background_completion =
            BackgroundDelegationCompletionPayload::is_background_completion_task(&task);
        let remote_progress =
            RemoteDelegationProgressPayload::is_remote_delegation_progress_task(&task);
        let mcp_async_progress =
            McpAsyncTaskProgressPayload::is_mcp_async_task_progress_task(&task);

        // Capture clones for the task-scoped closure (host/loop/context_engine are
        // shared handles; task + user_input are moved in).
        let react_loop = self.react_loop.clone();
        let owner_agent = self.owner_agent.clone();
        let context_engine = self.context_engine.clone();
        let session_for_scope = Arc::clone(&session);
        let pending_for_scope = pending;

        let result: Result<Value, String> = rrc::bind_task_scope(
            Some(task_id.to_string()),
            async move {
                // Bind TaskScoped for ReactLoop OUTPUT writes (Java polymorphic
                // writeStream on the same TaskScoped instance the scheduler set
                // current_task on).
                rrc::set_task_scoped_session(Arc::clone(&session_for_scope));
                let session = session_for_scope.get_inner();
                // Upgrade the weak host back-ref once for the whole task scope.
                // If the host agent was dropped, the task cannot execute.
                let owner_agent = match owner_agent.upgrade() {
                    Some(a) => a,
                    None => {
                        return Err("host agent dropped before task execution".to_string());
                    }
                };
                let mut mcp_progress_payload: Option<McpAsyncTaskProgressPayload> = None;
                remember_host_a2a_task_binding(session, task_id, &task);
                if ua_turn_seq >= 0 {
                    rrc::bind_ua_turn_seq(ua_turn_seq);
                }
                if background_completion || remote_progress || mcp_async_progress {
                    rrc::bind_background_completion_round(true);
                }
                if remote_progress {
                    rrc::bind_remote_delegation_progress_stage(Some(
                        &RemoteDelegationProgressPayload::read_progress_stage(&task),
                    ));
                    rrc::bind_remote_delegation_progress_payload(
                        RemoteDelegationProgressPayload::read_progress_payload(&task),
                    );
                } else if mcp_async_progress {
                    rrc::bind_remote_delegation_progress_stage(Some(
                        &McpAsyncTaskProgressPayload::read_progress_stage(&task),
                    ));
                    mcp_progress_payload = McpAsyncTaskProgressPayload::read_progress_payload(&task);
                    if mcp_progress_payload.is_none() {
                        if let Some(mcp_task_id) = McpAsyncTaskProgressPayload::read_mcp_task_id(&task)
                        {
                            mcp_progress_payload = McpAsyncTaskProgressHolder::peek(&mcp_task_id);
                        }
                    }
                    rrc::bind_mcp_async_task_progress_payload(
                        mcp_progress_payload.clone(),
                    );
                    // Mirror Java `TaskScopedAgentSessionApi.reopenStreamIfNeeded(
                    // session)`: MCP progress may arrive after the chat stream
                    // closed (agent-events SSE / AsyncStreamQueue) — reopen the
                    // emitter/queue so the progress writes still reach the
                    // frontend instead of being dropped on a closed stream.
                    session_for_scope.reopen_stream_if_needed();
                }
                bind_deferred_a2a_task_id_for_execution(&task, mcp_progress_payload.as_ref());
                // Per-round shared-FG-history gate (mirrors Java
                // ReActTaskExecutor.bindMergeSharedSessionHistory): only true
                // background completion / MCP terminal continue_react merge;
                // speak-only progress rounds stay isolated.
                rrc::bind_merge_shared_session_history(resolve_merge_shared_session_history(
                    background_completion,
                    remote_progress,
                    mcp_async_progress,
                    mcp_progress_payload.as_ref(),
                    react_loop.background_completion_policy(),
                ));

                let mut streamed = HashMap::new();
                streamed.insert(REACT_LLM_OUTPUT_STREAMED.to_string(), Value::Bool(false));
                session.update_state(streamed);

                // Do NOT hold context_engine across run(): barge placeholder
                // (RoutingEventHandler) must lock the same engine after U1's
                // first A while U1 is still awaiting navi A2A. run() only
                // briefly locks for prepare / mid-loop UA writeback / finally.
                let ability_manager: &dyn AbilityManager = owner_agent.get_ability_manager();
                let agent_tag: &str = owner_agent.get_card().id();
                let agent_owner = owner_agent.as_agent_ref();
                let run_result = if let Some(pending) = pending_for_scope {
                    let query = resolve_pending_query(&pending, &user_input);
                    react_loop
                        .run_from_pending(
                            pending.response().clone(),
                            pending.context().clone(),
                            query,
                            session,
                            Arc::clone(&context_engine),
                            ability_manager,
                            agent_owner,
                            agent_tag,
                        )
                        .await
                } else {
                    react_loop
                        .run(
                            &user_input,
                            session,
                            Arc::clone(&context_engine),
                            ability_manager,
                            agent_owner,
                            agent_tag,
                        )
                        .await
                };

                let final_result = match run_result {
                    Ok(ref result) => {
                        if background_completion {
                            if owner_agent.publish_background_completion_as_async_summary() {
                                let sink = owner_agent.get_mcp_async_task_result_sink();
                                log::info!(
                                    "[BARGE-ATTR] bg_completion publish sessionId={} sinkPresent={} taskId={}",
                                    session.session_id(),
                                    sink.is_some(),
                                    task.task_id
                                );
                                BackgroundDelegationResultPublisher::publish_completion(
                                    sink.as_deref(),
                                    session,
                                    &task,
                                    result,
                                );
                            }
                            settle_deferred_a2a_handoff(&task, result);
                        } else if mcp_async_progress {
                            // Mark the MCP lifecycle terminal, then close the
                            // deferred A2A slot when the background chain exits
                            // (mirrors Java ReActTaskExecutor success branch:
                            // `markMcpProgressTerminalIfNeeded` →
                            // `maybeSettleAfterProgressReact`).
                            mark_mcp_progress_terminal_if_needed(
                                mcp_progress_payload.as_ref(),
                            );
                            crate::duplexagent::react::mcp_continue_react_a2a_settle_support::maybe_settle_after_progress_react(
                                react_loop.background_completion_policy(),
                                mcp_progress_payload.as_ref(),
                                result.as_object(),
                            )
                            .await;
                        } else if remote_progress {
                            let stage = RemoteDelegationProgressPayload::read_progress_stage(&task);
                            if RemoteDelegationProgressPayload::STAGE_CANCELLED
                                .eq_ignore_ascii_case(&stage)
                                || RemoteDelegationProgressPayload::STAGE_COMPLETED
                                    .eq_ignore_ascii_case(&stage)
                                || RemoteDelegationProgressPayload::STAGE_FAILED
                                    .eq_ignore_ascii_case(&stage)
                            {
                                if let Some(mcp_task_id) =
                                    RemoteDelegationProgressPayload::read_mcp_task_id(&task)
                                {
                                    remote_mcp_lifecycle::mark_terminal(&mcp_task_id, &stage);
                                }
                            }
                        }
                        run_result
                    }
                    Err(ref e) => {
                        if background_completion {
                            fail_deferred_a2a_handoff(&task, Some(e.as_str()));
                        } else if mcp_async_progress {
                            // Mirrors Java ReActTaskExecutor catch-branch →
                            // `maybeFailAfterProgressReact`.
                            crate::duplexagent::react::mcp_continue_react_a2a_settle_support::maybe_fail_after_progress_react(
                                react_loop.background_completion_policy(),
                                mcp_progress_payload.as_ref(),
                                Some(e.as_str()),
                            )
                            .await;
                        }
                        run_result
                    }
                };

                // finally: clear the deferred A2A task id. The task scope itself
                // auto-clears on scope exit (mirrors Java `clearTaskScope`).
                deferred_a2a_settle::clear_current_a2a_task_id();

                final_result
            },
        )
        .await;

        let result = result?;

        log::info!(
            "[EXECUTOR] done sessionId={}, executorType={}, taskId={}, resultType={}",
            session.session_id(),
            Self::TASK_TYPE,
            task_id,
            // Java logs `result != null ? result.get("result_type") : null` —
            // an absent type prints as "null" (String.valueOf semantics).
            result
                .get("result_type")
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_else(|| "null".to_string()),
        );

        let inner = session.get_inner();
        let has_output_stream = stream_support::has_output_stream(inner);
        let llm_output_streamed = inner
            .get_state(REACT_LLM_OUTPUT_STREAMED)
            .map(|v| v == Value::Bool(true))
            .unwrap_or(false);
        let payload = streaming_completion_payload(&result, has_output_stream, llm_output_streamed);
        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::task_completion(vec![DataFrame::json(payload)]),
        )
        .with_last_chunk();
        Ok(vec![chunk])
    }
}

// ---------------------------------------------------------------------------
// Helpers - mirrors of Java `ReActTaskExecutor` private statics.
// ---------------------------------------------------------------------------

/// Extract the user-input Map from a react task's inputs. Mirrors Java
/// `extractTaskInputs`. Prefers the Map carrying a `query` (the real user
/// input); falls back to the first Map. Typed `LlmPendingResult` is not stored
/// in `task.inputs` on the rust path (see `llm_pending_task_registry`).
fn extract_task_inputs(task: &Task) -> Result<Value, String> {
    if task.inputs.is_empty() {
        return Err("react task missing inputs".to_string());
    }
    let mut user_input: Option<Value> = None;
    for df in &task.inputs {
        if let DataFrame::Json { data } = df {
            if let Value::Object(map) = data {
                if map.contains_key("query") {
                    user_input = Some(data.clone());
                } else if user_input.is_none() {
                    user_input = Some(data.clone());
                }
            }
        }
    }
    user_input.ok_or_else(|| "react task inputs must include user input Map".to_string())
}

/// Resolve the user query for `run_from_pending`. Mirrors Java
/// `ReactLoop.runFromPending` (user message content, then task user-input map).
fn resolve_pending_query(
    pending: &crate::duplexagent::matcher::coordinator::llm_pending_result::LlmPendingResult,
    user_input: &Value,
) -> String {
    let from_message = match &pending.user_message().content {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if !from_message.trim().is_empty() {
        return from_message;
    }
    user_input
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .unwrap_or("")
        .to_string()
}

/// Build the streaming task-completion payload, omitting the full `output` when
/// it was already streamed as `llm_output` (to avoid replaying the entire
/// answer over A2A/SSE). Mirrors Java `streamingCompletionPayload`. The two
/// session-derived flags (`has_output_stream`, `llm_output_streamed`) are
/// resolved by the caller so the core logic is pure and testable.
pub(crate) fn streaming_completion_payload(
    result: &Value,
    has_output_stream: bool,
    llm_output_streamed: bool,
) -> Value {
    if !has_output_stream {
        return result.clone();
    }
    let mut payload = Map::new();
    if let Some(result_type) = result.get("result_type") {
        payload.insert("result_type".to_string(), result_type.clone());
    }
    let result_type_str = result
        .get("result_type")
        .and_then(Value::as_str)
        .unwrap_or("");
    if "input_required".eq_ignore_ascii_case(result_type_str) {
        if let Some(output) = result.get("output") {
            if let Some(s) = value_to_string(output).filter(|s| !s.trim().is_empty()) {
                payload.insert("output".to_string(), Value::String(s));
            }
        }
        return Value::Object(payload);
    }
    let is_error = result
        .get("error")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let force_finish = result
        .get("_force_finish")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(output) = result.get("output") {
        if let Some(s) = value_to_string(output).filter(|s| !s.trim().is_empty()) {
            if is_error || !llm_output_streamed || force_finish {
                payload.insert("output".to_string(), Value::String(s));
            }
        }
    }
    if is_error {
        payload.insert("error".to_string(), Value::Bool(true));
        if let Some(message) = result.get("message") {
            if let Some(s) = value_to_string(message).filter(|s| !s.trim().is_empty()) {
                payload.insert("message".to_string(), Value::String(s));
            }
        }
    }
    Value::Object(payload)
}

/// Remember the host-task-id -> a2a-task-id binding on the session state, so a
/// later user-ack can settle the right deferred handoff. Mirrors Java
/// `rememberHostA2aTaskBinding`.
fn remember_host_a2a_task_binding(session: &AgentSessionApi, host_task_id: &str, task: &Task) {
    let Some(metadata) = task.metadata.as_ref().and_then(Value::as_object) else {
        return;
    };
    let Some(a2a_task_id) =
        metadata.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID)
    else {
        return;
    };
    let Some(a2a_task_id_str) = value_to_string(a2a_task_id).filter(|s| !s.trim().is_empty())
    else {
        return;
    };
    let mut map = Map::new();
    if let Some(Value::Object(existing)) =
        session.get_state(InFlightDelegationKeys::STATE_HOST_A2A_TASK_MAP)
    {
        for (k, v) in existing {
            map.insert(k.clone(), v.clone());
        }
    }
    map.insert(
        host_task_id.to_string(),
        Value::String(a2a_task_id_str.clone()),
    );
    let mut state = HashMap::new();
    state.insert(
        InFlightDelegationKeys::STATE_HOST_A2A_TASK_MAP.to_string(),
        Value::Object(map),
    );
    session.update_state(state);
    // Cross-task mirror so JNI Interrupt rail / current_a2a_task_id resolve
    // before/without task_local bind on the A2A poll loop.
    deferred_a2a_settle::bind_for_host_task(host_task_id, Some(&a2a_task_id_str));
}

/// Re-bind the inbound A2A task id on the react worker task-local (the A2A
/// handler binds it on its own thread; tool rails and MCP handoff run here).
/// Mirrors Java `bindDeferredA2aTaskIdForExecution`.
/// Mirror Java `ReActTaskExecutor.resolveMergeSharedSessionHistory`: only true
/// background completion (not remote/mcp progress) or MCP terminal
/// `continue_react` rounds merge shared FG history; speak-only progress rounds
/// stay isolated.
fn resolve_merge_shared_session_history(
    background_completion: bool,
    remote_progress: bool,
    mcp_async_progress: bool,
    mcp_progress_payload: Option<&McpAsyncTaskProgressPayload>,
    policy: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
) -> bool {
    if background_completion && !remote_progress && !mcp_async_progress {
        return true;
    }
    if remote_progress && !mcp_async_progress {
        return false;
    }
    if !mcp_async_progress {
        return false;
    }
    let Some(stage) = mcp_progress_payload
        .map(|p| p.stage().to_string())
        .filter(|s| !s.trim().is_empty())
        .or_else(rrc::get_remote_delegation_progress_stage)
    else {
        return false;
    };
    if !is_terminal_mcp_progress_stage(&stage) {
        return false;
    }
    policy.continues_react_on_mcp_terminal()
}

/// Mirror Java `isTerminalMcpProgressStage`.
fn is_terminal_mcp_progress_stage(stage: &str) -> bool {
    RemoteDelegationProgressPayload::STAGE_COMPLETED.eq_ignore_ascii_case(stage)
        || RemoteDelegationProgressPayload::STAGE_CANCELLED.eq_ignore_ascii_case(stage)
        || RemoteDelegationProgressPayload::STAGE_FAILED.eq_ignore_ascii_case(stage)
}

fn bind_deferred_a2a_task_id_for_execution(
    task: &Task,
    mcp_progress_payload: Option<&McpAsyncTaskProgressPayload>,
) {
    let mut a2a_task_id = read_deferred_a2a_task_id(task);
    let blank = a2a_task_id
        .as_deref()
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if blank {
        if let Some(payload) = mcp_progress_payload {
            if let Some(id) = payload.a2a_task_id() {
                a2a_task_id = Some(id.to_string());
            }
        }
    }
    if let Some(id) = a2a_task_id.filter(|s| !s.trim().is_empty()) {
        // Host React task map + task_local: JNI Interrupt rail resolves via
        // DeferredA2aHandoffSettle.currentA2aTaskId after rust→Java bind.
        deferred_a2a_settle::set_current_a2a_task_id(Some(id.clone()));
        if let Some(host) = rrc::current_task_id() {
            deferred_a2a_settle::bind_for_host_task(&host, Some(&id));
        }
        log::info!(
            "[DEFERRED-SETTLE] bind host React a2aTaskId={} hostTaskId={:?}",
            id,
            rrc::current_task_id()
        );
    }
}

/// Read the deferred (or remote) A2A task id from task metadata. Mirrors Java
/// `readDeferredA2aTaskId`.
fn read_deferred_a2a_task_id(task: &Task) -> Option<String> {
    let metadata = task.metadata.as_ref().and_then(Value::as_object)?;
    if let Some(v) = metadata.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID) {
        if let Some(s) = value_to_string(v).filter(|s| !s.trim().is_empty()) {
            return Some(s);
        }
    }
    if let Some(v) = metadata.get(InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID) {
        if let Some(s) = value_to_string(v).filter(|s| !s.trim().is_empty()) {
            return Some(s);
        }
    }
    None
}

/// Settle the deferred A2A handoff with the react result: normalize the result
/// type/output, and - when an MCP long-hang still owns the A2A task - publish
/// the result as delegation progress instead of a terminal answer. Mirrors Java
/// `settleDeferredA2aHandoff`.
fn settle_deferred_a2a_handoff(task: &Task, result: &Value) {
    let Some(metadata) = task.metadata.as_ref().and_then(Value::as_object) else {
        return;
    };
    let Some(a2a_task_id) =
        metadata.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID)
    else {
        return;
    };
    let Some(a2a_task_id_str) = value_to_string(a2a_task_id).filter(|s| !s.trim().is_empty())
    else {
        return;
    };

    let mut settle = Map::new();
    if let Value::Object(map) = result {
        for (k, v) in map {
            settle.insert(k.clone(), v.clone());
        }
    }

    // MCP async-handoff background round: UI-only for the terminal answer —
    // but mid-flight `delegation_progress` must still reach SA (then rearm the
    // slot). Mirrors Java `shouldSkipMcpLongHangBackgroundSettle` (1ac14fd6).
    if should_skip_mcp_long_hang_background_settle(
        task,
        &a2a_task_id_str,
        settle.get("result_type"),
    ) {
        log::info!(
            "[DEFERRED-SETTLE] skip background complete; MCP long-hang owns a2aTaskId={}",
            a2a_task_id_str
        );
        return;
    }

    // Ensure a result_type (default "answer").
    let rt_blank = settle
        .get("result_type")
        .and_then(|v| value_to_string(v).map(|s| s.trim().is_empty()))
        .unwrap_or(true);
    if rt_blank {
        settle.insert(
            "result_type".to_string(),
            Value::String("answer".to_string()),
        );
    }
    // Background A2A is for SA async display - normalize non-settling leftovers
    // to "answer".
    let rt_str = settle
        .get("result_type")
        .and_then(Value::as_str)
        .unwrap_or("");
    if "background_delegation_handoff".eq_ignore_ascii_case(rt_str) {
        settle.insert(
            "result_type".to_string(),
            Value::String("answer".to_string()),
        );
    }

    // Prefer notify_sa_msg message already folded into output; keep the settle
    // payload short - never invent from raw search tool JSON. Java checks
    // `output == null || String.valueOf(output).isBlank()` first — a BLANK
    // output also falls through to `response` (not just an absent one).
    let output_val = settle
        .get("output")
        .cloned()
        .filter(|v| value_to_string(v).map(|s| !s.trim().is_empty()).unwrap_or(false));
    let output_val = output_val.or_else(|| {
        settle
            .get("response")
            .cloned()
            .filter(|v| value_to_string(v).map(|s| !s.trim().is_empty()).unwrap_or(false))
    });
    match output_val
        .as_ref()
        .and_then(value_to_string)
        .filter(|s| !s.trim().is_empty())
    {
        Some(s) => {
            settle.insert("output".to_string(), Value::String(s));
        }
        None => {
            settle.insert(
                "output".to_string(),
                Value::String("后台委派结果已同步".to_string()),
            );
        }
    }

    deferred_a2a_settle::complete(&a2a_task_id_str, Some(Value::Object(settle)));
}

/// Whether the MCP long-hang BG complete should skip deferred settle —
/// mirrors Java `shouldSkipMcpLongHangBackgroundSettle`: skip only when the
/// round came from an MCP async handoff (`_meta.mcp_task_id` stamped), the
/// deferred slot is still open, and the result is NOT mid-flight
/// `delegation_progress` (that still settles so a barge-superseded notify can
/// reach SA, then the slot is rearmed).
fn should_skip_mcp_long_hang_background_settle(
    task: &Task,
    a2a_task_id: &str,
    result_type: Option<&Value>,
) -> bool {
    is_mcp_async_handoff_background_task(task)
        && deferred_a2a_settle::has_pending(a2a_task_id)
        && !deferred_a2a_settle::is_delegation_progress_type(result_type)
}

/// True when this background completion was spawned from an MCP async handoff
/// (`_meta.mcp_task_id` stamped on the task) — the MCP progress settles the
/// slot; this round only publishes UI. Mirrors Java
/// `isMcpAsyncHandoffBackgroundTask`.
fn is_mcp_async_handoff_background_task(task: &Task) -> bool {
    let Some(metadata) = task.metadata.as_ref().and_then(Value::as_object) else {
        return false;
    };
    metadata
        .get(InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID)
        .and_then(value_to_string)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

/// Mark the MCP task lifecycle terminal after a terminal continue_react round
/// — mirrors Java `markMcpProgressTerminalIfNeeded` (called right before
/// `maybeSettleAfterProgressReact` in the mcp-async success branch).
fn mark_mcp_progress_terminal_if_needed(payload: Option<&McpAsyncTaskProgressPayload>) {
    let Some(payload) = payload else {
        return;
    };
    let Some(mcp_task_id) = payload.mcp_task_id() else {
        return;
    };
    let stage = payload.stage();
    if is_terminal_mcp_progress_stage(&stage) {
        remote_mcp_lifecycle::mark_terminal(&mcp_task_id, &stage);
    }
}

/// Fail the deferred A2A handoff with an error. Mirrors Java
/// `failDeferredA2aHandoff`.
fn fail_deferred_a2a_handoff(task: &Task, error: Option<&str>) {
    let Some(metadata) = task.metadata.as_ref().and_then(Value::as_object) else {
        return;
    };
    let Some(a2a_task_id) =
        metadata.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID)
    else {
        return;
    };
    let Some(a2a_task_id_str) = value_to_string(a2a_task_id).filter(|s| !s.trim().is_empty())
    else {
        return;
    };
    deferred_a2a_settle::fail(&a2a_task_id_str, error);
}

/// Mirror Java `String.valueOf(Object)` for a serde `Value`: JSON-null -> `None`
/// (java `Map.get` returns null for absent keys AND JSON-null values), String ->
/// the string, other -> its JSON serialization. Replicates the private
/// `value_to_string` in `background_delegation_result_publisher`.
fn value_to_string(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

/// `ReActTaskExecutor` satisfies the duplex executor seam - its inherent
/// `execute_ability` takes `Arc<TaskScopedAgentSessionApi>` (matching Java's
/// TaskScoped session for OUTPUT write routing). The pause/cancel defaults
/// (no-op) mirror Java's `ReActTaskExecutor` which does not override
/// `canPause`/`canCancel`.
#[async_trait]
impl DuplexTaskExecutor for ReActTaskExecutor {
    async fn execute_ability(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<Vec<ControllerOutputChunk>, String> {
        // Delegate to the inherent method (inherent methods take priority over
        // trait methods, so this is not recursive).
        ReActTaskExecutor::execute_ability(self, task_id, session).await
    }

    // Mirror Java `ReActTaskExecutor`: react tasks cannot be paused but are
    // always cancellable (`canCancel -> true`, `cancel -> true`).
    async fn can_pause(&self, _task_id: &str, _session_id: &str) -> PauseCheckResult {
        PauseCheckResult::new(false, "react task cannot be paused")
    }

    async fn pause(&self, _task_id: &str, _session_id: &str) -> bool {
        false
    }

    async fn can_cancel(&self, _task_id: &str, _session_id: &str) -> CancelCheckResult {
        CancelCheckResult::new(true, "")
    }

    async fn cancel(&self, _task_id: &str, _session_id: &str) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn task_with_inputs(inputs: Vec<Value>) -> Task {
        let mut task = Task::new("session-1", "task-1", "react");
        task.inputs = inputs
            .into_iter()
            .map(|v| match v {
                Value::Object(_) => DataFrame::json(v),
                _ => DataFrame::text(v.to_string().trim_matches('"')),
            })
            .collect();
        task
    }

    fn task_with_metadata(metadata: Value) -> Task {
        let mut task = Task::new("session-1", "task-1", "react");
        task.metadata = Some(metadata);
        task
    }

    // ---- extract_task_inputs ----

    #[test]
    fn extract_inputs_prefers_query_bearing_map() {
        // First Map lacks `query` (a degraded LlmPendingResult), second carries
        // `query` - the query-bearing Map must win.
        let task = task_with_inputs(vec![
            json!({"response": "pending-stub"}),
            json!({"query": "where is the cafe"}),
        ]);
        let got = extract_task_inputs(&task).unwrap();
        assert_eq!(got, json!({"query": "where is the cafe"}));
    }

    #[test]
    fn extract_inputs_falls_back_to_first_map() {
        let task = task_with_inputs(vec![json!({"foo": "bar"})]);
        let got = extract_task_inputs(&task).unwrap();
        assert_eq!(got, json!({"foo": "bar"}));
    }

    #[test]
    fn extract_inputs_errors_when_empty() {
        let task = task_with_inputs(vec![]);
        let err = extract_task_inputs(&task).unwrap_err();
        assert!(err.contains("missing inputs"));
    }

    #[test]
    fn extract_inputs_errors_when_no_map() {
        // Only a text frame - no user-input Map.
        let mut task = Task::new("s", "t", "react");
        task.inputs = vec![DataFrame::text("just text")];
        let err = extract_task_inputs(&task).unwrap_err();
        assert!(err.contains("user input Map"));
    }

    // ---- streaming_completion_payload ----

    #[test]
    fn streaming_payload_no_output_stream_returns_result_unchanged() {
        let result = json!({"result_type": "answer", "output": "hello"});
        let got = streaming_completion_payload(&result, false, false);
        assert_eq!(got, result);
    }

    #[test]
    fn streaming_payload_input_required_keeps_output() {
        let result = json!({"result_type": "input_required", "output": "need more info"});
        let got = streaming_completion_payload(&result, true, true);
        assert_eq!(
            got.get("output").and_then(Value::as_str),
            Some("need more info")
        );
        assert_eq!(
            got.get("result_type").and_then(Value::as_str),
            Some("input_required")
        );
    }

    #[test]
    fn streaming_payload_omits_output_when_already_streamed() {
        let result = json!({"result_type": "answer", "output": "streamed answer"});
        let got = streaming_completion_payload(&result, true, true);
        // llm_output_streamed=true and not error/force_finish -> output omitted.
        assert!(got.get("output").is_none());
    }

    #[test]
    fn streaming_payload_keeps_output_when_not_streamed() {
        let result = json!({"result_type": "answer", "output": "fresh answer"});
        let got = streaming_completion_payload(&result, true, false);
        assert_eq!(
            got.get("output").and_then(Value::as_str),
            Some("fresh answer")
        );
    }

    #[test]
    fn streaming_payload_keeps_output_on_error_even_if_streamed() {
        let result = json!({
            "result_type": "answer",
            "output": "boom",
            "error": true,
            "message": "something failed"
        });
        let got = streaming_completion_payload(&result, true, true);
        assert_eq!(got.get("output").and_then(Value::as_str), Some("boom"));
        assert_eq!(got.get("error"), Some(&Value::Bool(true)));
        assert_eq!(
            got.get("message").and_then(Value::as_str),
            Some("something failed")
        );
    }

    #[test]
    fn streaming_payload_force_finish_keeps_output() {
        let result = json!({"result_type": "answer", "output": "forced", "_force_finish": true});
        let got = streaming_completion_payload(&result, true, true);
        assert_eq!(got.get("output").and_then(Value::as_str), Some("forced"));
    }

    #[test]
    fn streaming_payload_omits_blank_output() {
        let result = json!({"result_type": "answer", "output": "   "});
        let got = streaming_completion_payload(&result, true, false);
        assert!(got.get("output").is_none());
    }

    // ---- value_to_string ----

    #[test]
    fn value_to_string_maps_null_string_other() {
        assert_eq!(value_to_string(&Value::Null), None);
        assert_eq!(value_to_string(&json!("abc")), Some("abc".to_string()));
        assert_eq!(value_to_string(&json!(42)), Some("42".to_string()));
        assert_eq!(value_to_string(&json!(true)), Some("true".to_string()));
    }

    // ---- read_deferred_a2a_task_id ----

    #[test]
    fn read_deferred_prefers_deferred_key() {
        let task = task_with_metadata(json!({
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID: "a2a-deferred",
            InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID: "a2a-remote"
        }));
        assert_eq!(
            read_deferred_a2a_task_id(&task).as_deref(),
            Some("a2a-deferred")
        );
    }

    #[test]
    fn read_deferred_falls_back_to_remote_key() {
        let task = task_with_metadata(json!({
            InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID: "a2a-remote"
        }));
        assert_eq!(
            read_deferred_a2a_task_id(&task).as_deref(),
            Some("a2a-remote")
        );
    }

    #[test]
    fn read_deferred_skips_blank_and_returns_none() {
        let task = task_with_metadata(json!({
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID: "  ",
            InFlightDelegationKeys::METADATA_EVENT_A2A_TASK_ID: Value::Null
        }));
        assert_eq!(read_deferred_a2a_task_id(&task), None);
    }

    #[test]
    fn read_deferred_none_without_metadata() {
        let task = Task::new("s", "t", "react");
        assert_eq!(read_deferred_a2a_task_id(&task), None);
    }

    // ---- bind_deferred_a2a_task_id_for_execution ----

    #[tokio::test]
    async fn bind_deferred_sets_current_a2a_task_id_from_task() {
        let task = task_with_metadata(json!({
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID: "a2a-1"
        }));
        deferred_a2a_settle::bind_a2a_task_id(None, async {
            bind_deferred_a2a_task_id_for_execution(&task, None);
            assert_eq!(
                deferred_a2a_settle::current_a2a_task_id().as_deref(),
                Some("a2a-1")
            );
        })
        .await;
    }

    #[test]
    fn resolve_merge_shared_session_history_round_types() {
        use crate::duplexagent::react::background_completion_policy::{
            BackgroundCompletionPolicy, McpTerminalMode,
        };
        let bg_policy = BackgroundCompletionPolicy::builder().build();
        // True background completion (not remote/mcp) merges.
        assert!(resolve_merge_shared_session_history(
            true, false, false, None, &bg_policy
        ));
        // Remote progress never merges.
        assert!(!resolve_merge_shared_session_history(
            false, true, false, None, &bg_policy
        ));
        assert!(!resolve_merge_shared_session_history(
            true, true, false, None, &bg_policy
        ));
        // MCP working / input_required speak-only rounds stay isolated.
        let working = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .mcp_task_id(Some("mcp-1".to_string()))
            .build()
            .unwrap();
        assert!(!resolve_merge_shared_session_history(
            false,
            false,
            true,
            Some(&working),
            &bg_policy
        ));
        // MCP terminal merges only under a continue_react policy.
        let terminal = McpAsyncTaskProgressPayload::builder()
            .stage(RemoteDelegationProgressPayload::STAGE_COMPLETED)
            .mcp_task_id(Some("mcp-1".to_string()))
            .build()
            .unwrap();
        assert!(!resolve_merge_shared_session_history(
            false,
            false,
            true,
            Some(&terminal),
            &bg_policy
        ));
        let cr_policy = BackgroundCompletionPolicy::builder()
            .mcp_terminal_mode(McpTerminalMode::ContinueReact)
            .build();
        assert!(resolve_merge_shared_session_history(
            false,
            false,
            true,
            Some(&terminal),
            &cr_policy
        ));
    }

    #[tokio::test]
    async fn bind_deferred_falls_back_to_mcp_payload_a2a_task_id() {
        // No a2a id in task metadata, but the mcp progress payload carries one.
        let task = Task::new("s", "t", "react");
        let payload = McpAsyncTaskProgressPayload::builder()
            .stage("working")
            .a2a_task_id(Some("a2a-from-mcp".to_string()))
            .build()
            .expect("stage is non-blank");
        deferred_a2a_settle::bind_a2a_task_id(None, async {
            bind_deferred_a2a_task_id_for_execution(&task, Some(&payload));
            assert_eq!(
                deferred_a2a_settle::current_a2a_task_id().as_deref(),
                Some("a2a-from-mcp")
            );
        })
        .await;
    }

    // ---- settle_deferred_a2a_handoff / fail_deferred_a2a_handoff ----

    #[tokio::test]
    async fn settle_completes_slot_with_normalized_answer() {
        // Keep the register receiver alive across the complete() call: tokio
        // watch::Sender::send returns Err (and does NOT store the value) when no
        // receiver is subscribed. In real usage the A2A handler holds this
        // receiver while awaiting; the test must mirror that.
        let _rx = deferred_a2a_settle::register("a2a-settle-1");
        let task = task_with_metadata(json!({
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID: "a2a-settle-1"
        }));
        // result_type missing + blank output -> normalized to "answer" with the
        // default sync message.
        settle_deferred_a2a_handoff(&task, &json!({}));
        let settled = deferred_a2a_settle::await_result("a2a-settle-1", Duration::from_secs(1))
            .await
            .expect("slot should be fulfilled");
        assert_eq!(
            settled.get("result_type").and_then(Value::as_str),
            Some("answer")
        );
        assert_eq!(
            settled.get("output").and_then(Value::as_str),
            Some("后台委派结果已同步")
        );
    }

    #[tokio::test]
    async fn settle_keeps_result_type_and_output_when_present() {
        let _rx = deferred_a2a_settle::register("a2a-settle-2");
        let task = task_with_metadata(json!({
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID: "a2a-settle-2"
        }));
        settle_deferred_a2a_handoff(
            &task,
            &json!({"result_type": "answer", "output": "the real answer"}),
        );
        let settled = deferred_a2a_settle::await_result("a2a-settle-2", Duration::from_secs(1))
            .await
            .unwrap();
        assert_eq!(
            settled.get("result_type").and_then(Value::as_str),
            Some("answer")
        );
        assert_eq!(
            settled.get("output").and_then(Value::as_str),
            Some("the real answer")
        );
    }

    #[tokio::test]
    async fn settle_normalizes_background_delegation_handoff_to_answer() {
        let _rx = deferred_a2a_settle::register("a2a-settle-3");
        let task = task_with_metadata(json!({
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID: "a2a-settle-3"
        }));
        settle_deferred_a2a_handoff(
            &task,
            &json!({"result_type": "background_delegation_handoff", "output": "x"}),
        );
        let settled = deferred_a2a_settle::await_result("a2a-settle-3", Duration::from_secs(1))
            .await
            .unwrap();
        assert_eq!(
            settled.get("result_type").and_then(Value::as_str),
            Some("answer")
        );
    }

    #[tokio::test]
    async fn settle_blank_output_falls_back_to_response_like_java() {
        // Java `output == null || String.valueOf(output).isBlank()` — a blank
        // output falls through to `response`, not just an absent one.
        let _rx = deferred_a2a_settle::register("a2a-settle-4");
        let task = task_with_metadata(json!({
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID: "a2a-settle-4"
        }));
        settle_deferred_a2a_handoff(
            &task,
            &json!({"result_type": "answer", "output": "  ", "response": "from response"}),
        );
        let settled = deferred_a2a_settle::await_result("a2a-settle-4", Duration::from_secs(1))
            .await
            .unwrap();
        assert_eq!(
            settled.get("output").and_then(Value::as_str),
            Some("from response")
        );
    }

    #[tokio::test]
    async fn fail_completes_slot_with_error_payload() {
        let _rx = deferred_a2a_settle::register("a2a-fail-1");
        let task = task_with_metadata(json!({
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID: "a2a-fail-1"
        }));
        fail_deferred_a2a_handoff(&task, Some("kaboom"));
        let settled = deferred_a2a_settle::await_result("a2a-fail-1", Duration::from_secs(1))
            .await
            .unwrap();
        assert_eq!(
            settled.get("result_type").and_then(Value::as_str),
            Some("answer")
        );
        assert_eq!(settled.get("error"), Some(&Value::Bool(true)));
        assert!(settled
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or("")
            .contains("kaboom"));
    }

    #[test]
    fn settle_noop_without_deferred_a2a_metadata() {
        let task = Task::new("s", "t", "react");
        // No metadata -> settle is a no-op (no slot registered, no panic).
        settle_deferred_a2a_handoff(&task, &json!({"result_type": "answer"}));
        assert!(!deferred_a2a_settle::has_pending("rte-noop-none"));
    }

    // ---- MCP long-hang deferred settle skip (mirrors java 1ac14fd6 tests) ----

    fn mcp_handoff_background_task(a2a_task_id: &str, mcp_task_id: &str) -> Task {
        let mut task = Task::new("session-1", "bg-mcp-1", "react");
        let mut metadata = Map::new();
        metadata.insert(
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID.to_string(),
            json!(a2a_task_id),
        );
        metadata.insert(
            InFlightDelegationKeys::METADATA_EVENT_MCP_TASK_ID.to_string(),
            json!(mcp_task_id),
        );
        task.metadata = Some(Value::Object(metadata));
        task
    }

    #[test]
    fn mcp_long_hang_answer_still_skips_deferred_settle() {
        let a2a = "a2a-mcp-long-hang-1";
        deferred_a2a_settle::register(a2a);
        let task = mcp_handoff_background_task(a2a, "mcp-ui-1");
        assert!(
            should_skip_mcp_long_hang_background_settle(&task, a2a, Some(&json!("answer")))
        );
        // … and the settle path itself leaves the slot open.
        settle_deferred_a2a_handoff(&task, &json!({"result_type": "answer", "output": "x"}));
        assert!(deferred_a2a_settle::has_pending(a2a));
    }

    #[tokio::test]
    async fn mcp_long_hang_delegation_progress_is_not_skipped() {
        let a2a = "a2a-mcp-long-hang-2";
        let _rx = deferred_a2a_settle::register(a2a);
        let task = mcp_handoff_background_task(a2a, "mcp-ui-1");
        assert!(
            !should_skip_mcp_long_hang_background_settle(
                &task,
                a2a,
                Some(&json!("delegation_progress"))
            )
        );
        // Mid-flight progress still settles (slot fulfilled as-is).
        settle_deferred_a2a_handoff(
            &task,
            &json!({"result_type": "delegation_progress", "output": "通知"}),
        );
        let settled = deferred_a2a_settle::await_result(a2a, Duration::from_secs(1))
            .await
            .expect("progress settle must fulfill the slot");
        assert_eq!(
            settled.get("result_type").and_then(Value::as_str),
            Some("delegation_progress")
        );
    }

    #[test]
    fn non_mcp_background_is_never_skipped_by_this_gate() {
        let a2a = "a2a-non-mcp-1";
        deferred_a2a_settle::register(a2a);
        let mut task = Task::new("session-1", "bg-1", "react");
        let mut metadata = Map::new();
        metadata.insert(
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID.to_string(),
            json!(a2a),
        );
        task.metadata = Some(Value::Object(metadata));
        assert!(
            !should_skip_mcp_long_hang_background_settle(&task, a2a, Some(&json!("answer")))
        );
        assert!(!is_mcp_async_handoff_background_task(&task));
        assert!(is_mcp_async_handoff_background_task(&mcp_handoff_background_task(a2a, "mcp")));
    }

    // ---- task_type sanity ----

    #[test]
    fn task_type_constant_is_react() {
        assert_eq!(ReActTaskExecutor::TASK_TYPE, "react");
    }
}
