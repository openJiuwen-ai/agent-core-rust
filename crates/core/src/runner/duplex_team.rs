//! Duplex team agent adapters (P2: duplex supervisor, P3: duplex worker).
//!
//! `multi_agent` must not name `crate::duplexagent`, and `duplexagent` must
//! not name `crate::multi_agent` (architecture gates). `runner` is the
//! integration layer allowed to name both, so the duplex wrappers live here:
//!
//! - [`DuplexTeamAgent::new_supervisor`] exposes a `CommunicableAgent` mixin
//!   for `TeamRuntime::wrap_provider` auto-binding, plus the duplex ability
//!   manager where P2P worker cards and the dispatch hook live.
//! - [`DuplexTeamAgent::new_worker`] is the same wrapper without the mixin.
//!
//! `invoke_shared(&self)` uses `DuplexReActAgent::invoke_controller`, which is
//! `&self`, so multiple turns can call the same agent concurrently without a
//! `&mut` lock. The `BaseAgent::stream` trait method is a stub on
//! `DuplexReActAgent`; the real progress stream is `stream_via_controller`.
//!
//! **Construction seam.** `DuplexReActAgent::new` is async while
//! [`AgentFactory`](crate::single_agent::base::AgentFactory) is sync, so hosts
//! pre-build the inner agent and capture it (plus the P2P dispatch state) in
//! the factory: [`DuplexTeamAgent::from_arc_with_p2p`]. The later wrapper is
//! what `TeamRuntime` binds, so `invoke_shared` refreshes the P2P link with
//! that wrapper's runtime-bound `CommunicableAgent`.
//!
//! **Input channel.** [`DuplexTeamAgent::send_input`] publishes an additional
//! user input on an existing session without opening a result stream; the
//! duplex controller routes it as a new UA turn (P2.4).

use std::any::Any;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use futures::Stream;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::controller_output::ControllerOutput;
use crate::controller::schema::controller_output_converter::ControllerOutputConverter;
use crate::controller::schema::event::EventType;
use crate::controller::task::{TaskFilter, TaskStatus};
use crate::duplexagent::delegation::in_flight_completed_tool_store::{
    InFlightCompletedToolStore, ParkOutcome,
};
use crate::duplexagent::delegation::in_flight_placeholder_service::InFlightPlaceholderService;
use crate::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore;
use crate::duplexagent::duplex_ability_manager::DuplexAgentToolDispatch;
use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
use crate::duplexagent::react::late_tool_result_merge_rail::{LateToolResult, LateToolResultStore};
use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::models::message::{BaseMessage, ToolMessage};
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::tool_call::ToolCall;
use crate::multi_agent::team_runtime::CommunicableAgent;
use crate::multi_agent::teams::hierarchical_msgbus::P2PAbilityManager;
use crate::multi_agent_bridge::team_metadata;
use crate::runner::duplex_turns::{
    DuplexLateResultPolicy, DuplexTurnRegistry, DuplexTurnStatus, LateDelivery, SupersedeAck,
    SupersedeRequest,
};
use crate::session::session::Session;
use crate::session::stream::OutputSchema;
use crate::session::SessionApi;
use crate::single_agent::ability::{AbilityManager, BaseAbilityManager, ToolExecutionEntry};
use crate::single_agent::agent_callback_manager::AgentCallbackManager;
use crate::single_agent::agent_card::AgentCard;
use crate::single_agent::base::BaseAgent;
use crate::single_agent::prompt_builder::SystemPromptBuilder;
use crate::single_agent::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail};
use crate::single_agent::react_agent_config::ReActAgentConfig;

mod progress;

use progress::{default_progress_sink, progress_for_frame};
pub use progress::{
    forward_progress_event_to_team_events, set_global_progress_sink, DuplexProgressMode,
    DuplexProgressSink,
};

/// Mark the supervisor's active React host tasks superseded and commit
/// in-flight placeholders on the shared base-session context.
///
/// This is the team-level half of the single-foreground contract: the turn
/// registry marks the old turn `SUPERSEDED`, this helper makes the old
/// ReactLoop stop at its next checkpoint (cooperative) and closes any dangling
/// `A(tool_calls)` with a real `T` when available, otherwise a synthetic
/// placeholder. The new turn then reuses the same shared context.
pub async fn supersede_duplex_turn(
    agent: &DuplexReActAgent,
    session_id: &str,
    request: &SupersedeRequest,
) -> SupersedeAck {
    let controller = agent.controller();
    let Some(session) = controller.lookup_session(session_id).await else {
        return SupersedeAck::default();
    };
    let task_manager = controller.task_manager();
    let tasks = task_manager
        .get_task(&TaskFilter::by_session_id(session_id))
        .await
        .unwrap_or_default();
    let mut host_task_ids = Vec::new();
    for task in &tasks {
        if !matches!(
            task.status,
            TaskStatus::Submitted | TaskStatus::Working | TaskStatus::Waiting
        ) {
            continue;
        }
        if BackgroundDelegationCompletionPayload::is_background_completion_task(task) {
            continue;
        }
        host_task_ids.push(task.task_id.clone());
    }
    for host in &host_task_ids {
        SupersededHostTaskStore::mark(session.get_inner(), Some(host), None);
    }

    // AUTO/MERGE use the merge window; BACKGROUND publishes immediately and
    // DROP never waits.
    let grace_ms = match request.late_result_policy {
        DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge => {
            request.late_merge_grace_ms
        }
        DuplexLateResultPolicy::Background | DuplexLateResultPolicy::Drop => 0,
    };

    let mut abandoned_call_ids = Vec::new();
    {
        let engine_handle = agent.context_engine();
        let mut engine = engine_handle.lock().await;
        let result =
            InFlightPlaceholderService::commit_placeholders_for_new_user_turn_with_grace(
                &mut engine,
                session.get_inner(),
                0,
                grace_ms,
            )
            .await;
        for host in result.superseded_host_task_ids {
            if !host_task_ids.contains(&host) {
                host_task_ids.push(host);
            }
        }
        abandoned_call_ids.extend(result.abandoned_call_ids);
        // The scan closed these calls with their real parked T. A successor
        // turn that already created its context clone may still hold the
        // dangling A(tool_calls) without the T; queue the result so the merge
        // rail can inject it before the successor's next model call.
        if matches!(
            request.late_result_policy,
            DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge
        ) {
            let background_on_miss =
                matches!(request.late_result_policy, DuplexLateResultPolicy::Auto);
            for close in result.real_t_closes {
                LateToolResultStore::put(LateToolResult {
                    session_id: session_id.to_string(),
                    call_id: close.call_id,
                    tool_name: close.tool_name,
                    user_query: close.user_query,
                    output: close.content,
                    source_turn_id: request.source_turn_id.clone(),
                    background_on_miss,
                });
            }
        }
    }
    log::info!(
        "[duplex-turn] supersede session={} by={} hosts={:?} abandoned={:?}",
        session_id,
        request.superseded_by,
        host_task_ids,
        abandoned_call_ids
    );
    SupersedeAck {
        host_task_ids,
        detached_call_ids: Vec::new(),
        interrupted_call_ids: Vec::new(),
    }
}

/// Park a completed worker result under the supervisor's stable agent session
/// and the parent tool-call id.
///
/// AUTO/MERGE results that arrive while the merge window is still open are
/// stored for the supervisor's placeholder scan (the real `T`). When the scan
/// already closed the call synthetically, or the turn is already terminal, the
/// result is delivered as a background completion `U*` (AUTO / BACKGROUND) or
/// dropped (MERGE / DROP).
fn park_worker_result(context: &WorkerContext, value: &Value) -> LateDelivery {
    let (Some(base_session), Some(call_id)) = (
        context.agent_session_id.as_deref(),
        context.parent_tool_call_id.as_deref(),
    ) else {
        return LateDelivery::Dropped;
    };
    let text = match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };

    let registry = DuplexTurnRegistry::global();
    let policy = registry.late_result_policy(context.turn_id.as_deref());
    let status = registry.turn_status_value(context.turn_id.as_deref());

    // An explicit cancel is a hard stop: never speak the late result.
    if matches!(status, Some(DuplexTurnStatus::Cancelled)) {
        return LateDelivery::Dropped;
    }

    let barge = matches!(
        status,
        Some(DuplexTurnStatus::Superseding)
            | Some(DuplexTurnStatus::Superseded)
            | Some(DuplexTurnStatus::Completed)
            | Some(DuplexTurnStatus::Failed)
    );
    // Once the old turn is terminal the placeholder scan has run (or will
    // never run), so there is nothing left to merge into.
    let scan_done = matches!(
        status,
        Some(DuplexTurnStatus::Superseded)
            | Some(DuplexTurnStatus::Completed)
            | Some(DuplexTurnStatus::Failed)
    );

    if barge {
        match policy {
            // Background skips the merge window; Drop never delivers.
            DuplexLateResultPolicy::Background | DuplexLateResultPolicy::Drop => {
                return deliver_late_worker_result(context, &text, policy);
            }
            // The scan already ran (turn terminal): merge into a running
            // successor, or fall back to U* / drop.
            DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge if scan_done => {
                return deliver_late_worker_result(context, &text, policy);
            }
            // Auto/Merge while the scan is still running: park so the grace
            // window can consume it as the real T.
            DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge => {}
        }
    }

    let message = BaseMessage {
        role: "tool".to_string(),
        content: Value::String(text.clone()),
        name: None,
        tool_call_id: Some(call_id.to_string()),
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    };
    match InFlightCompletedToolStore::put_tool(base_session, message) {
        ParkOutcome::Stored => LateDelivery::MergeQueued,
        // The scan already wrote a synthetic T for this call: merge it into a
        // running successor turn, or publish/drop by policy.
        ParkOutcome::Late => deliver_late_worker_result(context, &text, policy),
        ParkOutcome::DuplicateLate => LateDelivery::Dropped,
    }
}

/// Deliver a late result after its synthetic placeholder was committed.
///
/// AUTO/MERGE first try the still-running successor turn's merge window (the
/// result is queued for [`LateToolResultMergeRail`]); if no successor is
/// running, AUTO falls back to a `U*` round and MERGE drops. BACKGROUND skips
/// the window, DROP never delivers.
fn deliver_late_worker_result(
    context: &WorkerContext,
    text: &str,
    policy: DuplexLateResultPolicy,
) -> LateDelivery {
    let (Some(session_id), Some(call_id), Some(turn_id)) = (
        context.agent_session_id.as_deref(),
        context.parent_tool_call_id.as_deref(),
        context.turn_id.as_deref(),
    ) else {
        return LateDelivery::Dropped;
    };
    if matches!(policy, DuplexLateResultPolicy::Drop) {
        return LateDelivery::Dropped;
    }
    let registry = DuplexTurnRegistry::global();
    match policy {
        // Background skips the merge window entirely.
        DuplexLateResultPolicy::Background => publish_late_worker_result(context, text),
        DuplexLateResultPolicy::Drop => LateDelivery::Dropped,
        DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge => {
            if registry.has_running_or_queued_successor(session_id, turn_id) {
                LateToolResultStore::put(LateToolResult {
                    session_id: session_id.to_string(),
                    call_id: call_id.to_string(),
                    tool_name: late_tool_name(context).to_string(),
                    user_query: context.user_query.clone(),
                    output: text.to_string(),
                    source_turn_id: turn_id.to_string(),
                    background_on_miss: matches!(policy, DuplexLateResultPolicy::Auto),
                });
                LateDelivery::MergeQueued
            } else if matches!(policy, DuplexLateResultPolicy::Auto) {
                publish_late_worker_result(context, text)
            } else {
                LateDelivery::Dropped
            }
        }
    }
}

fn late_tool_name(context: &WorkerContext) -> &str {
    if context.tool_name.trim().is_empty() {
        context.agent_id.as_str()
    } else {
        context.tool_name.as_str()
    }
}

/// Publish one late worker result as a background completion `U*` round via the
/// turn registry (policy decision already made by the caller).
fn publish_late_worker_result(context: &WorkerContext, text: &str) -> LateDelivery {
    let (Some(turn_id), Some(session_id), Some(call_id)) = (
        context.turn_id.as_deref(),
        context.agent_session_id.as_deref(),
        context.parent_tool_call_id.as_deref(),
    ) else {
        return LateDelivery::Dropped;
    };
    let tool_name = late_tool_name(context);
    let mut payload = BackgroundDelegationCompletionPayload::new(call_id, tool_name)
        .with_tool_result(json!({"output": text}))
        .with_result_type("answer")
        .with_had_placeholder(true);
    if let Some(query) = context
        .user_query
        .as_deref()
        .filter(|query| !query.trim().is_empty())
    {
        payload = payload.with_user_query(query);
    }
    log::info!(
        "[duplex-turn] late worker result session={} turn={} call={} tool={}",
        session_id,
        turn_id,
        call_id,
        tool_name
    );
    DuplexTurnRegistry::global().start_background_completion(turn_id, &payload)
}

/// Build the [`ReactRuntimeConfig`] a duplex supervisor's controller runs
/// with (P2.3).
///
/// Mirrors the model-config mapping in
/// [`SupervisorAgent::build`](crate::multi_agent::teams::SupervisorAgent):
/// client/request config, max iterations and the system prompt. The prompt is
/// supplied directly on the runtime config (the duplex ReactLoop reads
/// `system_prompt`); `prompt_builder` is never invoked for this agent.
pub fn supervisor_runtime_config(
    model_client: &ModelClientConfig,
    model_request: &ModelRequestConfig,
    system_prompt: &str,
    max_iterations: u32,
) -> ReactRuntimeConfig {
    let mut config = ReActAgentConfig::new();
    config.model_client_config = Some(model_client.clone());
    config.model_config_obj = Some(model_request.clone());
    config.configure_max_iterations(max_iterations);
    config.configure_prompt_template(vec![json!({
        "role": "system",
        "content": system_prompt,
    })]);
    config.model_provider = model_client.client_provider.clone();
    config.api_key = model_client.api_key.clone();
    config.api_base = model_client.api_base.clone();
    if !model_request.model_name.is_empty() {
        config.model_name = model_request.model_name.clone();
    }
    ReactRuntimeConfig::new(config, system_prompt)
}

/// Live snapshot of one duplex worker execution (P3.4/P3.5).
#[derive(Debug, Clone)]
pub struct DuplexWorkerSnapshot {
    pub worker_task_id: String,
    pub turn_id: Option<String>,
    pub parent_tool_call_id: Option<String>,
    pub agent_id: String,
    pub session_id: String,
    /// `running` / `completed` / `failed` / `cancelled`.
    pub status: String,
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
}

/// Correlation + progress state shared by one worker invocation and its
/// follow-up steer inputs.
struct WorkerContext {
    worker_task_id: String,
    turn_id: Option<String>,
    parent_tool_call_id: Option<String>,
    agent_id: String,
    /// Tool name the supervisor called (e.g. `car_agent`); used in the U*
    /// synthetic query.
    tool_name: String,
    /// Subtask passed to the worker; carried into the U* query as the
    /// "original request".
    user_query: Option<String>,
    session_id: String,
    /// Stable supervisor agent session; worker results are parked under it so
    /// the supervisor's placeholder scan can close with the real T.
    agent_session_id: Option<String>,
    started_at_ms: i64,
    progress: DuplexProgressMode,
    sink: Arc<dyn DuplexProgressSink>,
    seq: AtomicU64,
}

impl WorkerContext {
    fn from_session(
        session: &Session,
        agent_id: &str,
        user_query: Option<String>,
        progress: DuplexProgressMode,
        sink: Arc<dyn DuplexProgressSink>,
    ) -> Self {
        let worker_task_id = state_string(session, team_metadata::WORKER_TASK_ID)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        Self {
            worker_task_id,
            turn_id: state_string(session, team_metadata::TURN_ID),
            parent_tool_call_id: state_string(session, team_metadata::PARENT_TOOL_CALL_ID),
            agent_id: agent_id.to_string(),
            tool_name: state_string(session, team_metadata::TOOL_NAME)
                .unwrap_or_else(|| agent_id.to_string()),
            user_query,
            session_id: session.get_session_id().to_string(),
            agent_session_id: state_string(session, team_metadata::AGENT_SESSION_ID),
            started_at_ms: now_ms(),
            progress,
            sink,
            seq: AtomicU64::new(0),
        }
    }

    /// Build the `AGENT_PROGRESS` payload documented in
    /// `p0-interface-draft.md` §3.2.
    fn event(&self, stage: &str, payload: Value) -> Value {
        json!({
            "apiVersion": 1,
            "type": "AGENT_PROGRESS",
            "turnId": self.turn_id,
            "workerTaskId": self.worker_task_id,
            "parentToolCallId": self.parent_tool_call_id,
            "agentId": self.agent_id,
            "sessionId": self.session_id,
            "seq": self.seq.fetch_add(1, Ordering::SeqCst),
            "stage": stage,
            "payload": payload,
            "tsMs": now_ms(),
        })
    }
}

/// A worker registered while its invocation is in flight.
struct WorkerHandle {
    agent: Arc<DuplexReActAgent>,
    context: Arc<WorkerContext>,
    cancel: CancellationToken,
    snapshot: Arc<StdMutex<DuplexWorkerSnapshot>>,
}

impl Clone for WorkerHandle {
    fn clone(&self) -> Self {
        Self {
            agent: Arc::clone(&self.agent),
            context: Arc::clone(&self.context),
            cancel: self.cancel.clone(),
            snapshot: Arc::clone(&self.snapshot),
        }
    }
}

static WORKERS: OnceLock<StdMutex<HashMap<String, WorkerHandle>>> = OnceLock::new();

fn workers() -> &'static StdMutex<HashMap<String, WorkerHandle>> {
    WORKERS.get_or_init(|| StdMutex::new(HashMap::new()))
}

fn lookup_worker(worker_task_id: &str) -> Option<WorkerHandle> {
    workers()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(worker_task_id)
        .cloned()
}

/// Live duplex worker snapshots, newest first. Hosts/supervisors use the ids as
/// the targets of [`steer_worker`] / [`cancel_worker`] (P3.5).
pub fn list_duplex_workers() -> Vec<DuplexWorkerSnapshot> {
    let registry = workers()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut snapshots: Vec<DuplexWorkerSnapshot> = registry
        .values()
        .map(|handle| {
            handle
                .snapshot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        })
        .collect();
    snapshots.sort_by(|a, b| {
        b.started_at_ms
            .cmp(&a.started_at_ms)
            .then_with(|| a.worker_task_id.cmp(&b.worker_task_id))
    });
    snapshots
}

/// Deliver follow-up input to a running duplex worker (P3.5 steer). Returns
/// `false` when the worker id is unknown or already finished.
pub async fn steer_worker(worker_task_id: &str, inputs: Value) -> Result<bool, BaseError> {
    let Some(handle) = lookup_worker(worker_task_id) else {
        return Ok(false);
    };
    let session = Session::with_agent(Some(&handle.context.session_id), &handle.context.agent_id);
    let mut stream = handle
        .agent
        .stream_via_controller(inputs, &session, None)
        .await?;
    let context = Arc::clone(&handle.context);
    tokio::spawn(async move {
        drain_worker_stream(&mut stream, &context).await;
    });
    Ok(true)
}

/// Cancel a running duplex worker (P3.5). The invocation returns
/// `TEAM_CANCELLED`; other workers/turns are untouched.
pub async fn cancel_worker(worker_task_id: &str) -> Result<bool, BaseError> {
    let Some(handle) = lookup_worker(worker_task_id) else {
        return Ok(false);
    };
    {
        let mut snapshot = handle
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if snapshot.status == "running" {
            snapshot.status = "cancelled".to_string();
            snapshot.updated_at_ms = now_ms();
        }
    }
    handle.cancel.cancel();

    // Abort the controller tasks on this worker's session so the duplex
    // executor stops promptly; a submitted-but-not-yet-running task is marked
    // canceled directly (the scheduler only aborts running entries).
    let controller = handle.agent.controller();
    let task_manager = controller.task_manager();
    let tasks = task_manager
        .get_task(&TaskFilter::by_session_id(&handle.context.session_id))
        .await
        .unwrap_or_default();
    for task in tasks {
        if !matches!(
            task.status,
            TaskStatus::Submitted | TaskStatus::Working | TaskStatus::Waiting
        ) {
            continue;
        }
        let cancelled = controller.task_scheduler().cancel_task(&task.task_id).await;
        if !cancelled {
            task_manager
                .update_task_status(&task.task_id, TaskStatus::Canceled, None)
                .await;
        }
    }
    Ok(true)
}

/// Removes the worker from the registry when the invocation ends.
struct WorkerRegistration {
    worker_task_id: String,
    snapshot: Arc<StdMutex<DuplexWorkerSnapshot>>,
    cancel: CancellationToken,
}

impl WorkerRegistration {
    fn register(agent: Arc<DuplexReActAgent>, context: Arc<WorkerContext>) -> Self {
        let cancel = CancellationToken::new();
        let worker_task_id = context.worker_task_id.clone();
        let turn_id = context.turn_id.clone();
        let snapshot = Arc::new(StdMutex::new(DuplexWorkerSnapshot {
            worker_task_id: context.worker_task_id.clone(),
            turn_id: context.turn_id.clone(),
            parent_tool_call_id: context.parent_tool_call_id.clone(),
            agent_id: context.agent_id.clone(),
            session_id: context.session_id.clone(),
            status: "running".to_string(),
            started_at_ms: context.started_at_ms,
            updated_at_ms: context.started_at_ms,
        }));
        workers()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(
                worker_task_id.clone(),
                WorkerHandle {
                    agent,
                    context,
                    cancel: cancel.clone(),
                    snapshot: Arc::clone(&snapshot),
                },
            );
        // P4: correlate the worker with its turn so turn snapshots and
        // TURN_MERGED list live workers.
        if let Some(turn_id) = turn_id {
            super::duplex_turns::DuplexTurnRegistry::global()
                .note_worker_task(&turn_id, &worker_task_id);
        }
        Self {
            worker_task_id,
            snapshot,
            cancel,
        }
    }

    fn finish(&self, status: &str) {
        let mut snapshot = self
            .snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // `cancel_worker` may have set `cancelled` already; terminal status is
        // first-writer-wins.
        if snapshot.status == "running" {
            snapshot.status = status.to_string();
            snapshot.updated_at_ms = now_ms();
        }
    }
}

impl Drop for WorkerRegistration {
    fn drop(&mut self) {
        workers()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.worker_task_id);
    }
}

fn state_string(session: &Session, key: &str) -> Option<String> {
    session
        .get_state(key)
        .and_then(|value| value.as_str().map(str::to_string))
        .filter(|value| !value.is_empty())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// P2P-visible cancellation error (matches the async-team `TEAM_CANCELLED`
/// convention used by `run_agent_observed`).
fn cancelled_error(worker_task_id: &str) -> BaseError {
    build_error(
        StatusCode::RunnerRunAgentError,
        format!("worker task {worker_task_id} cancelled (TEAM_CANCELLED)"),
    )
}

/// Drain a follow-up (steer) stream and forward its progress. The result is
/// discarded; the original invocation owns the single-result response.
async fn drain_worker_stream(
    stream: &mut crate::duplexagent::duplex_controller::ParallelControllerStream,
    context: &WorkerContext,
) {
    loop {
        match stream.next_frame().await {
            Ok(Some(frame)) => {
                if let Some((stage, payload)) = progress_for_frame(context.progress, &frame) {
                    context.sink.emit(context.event(stage, payload)).await;
                }
            }
            Ok(None) => break,
            Err(error) => {
                log::warn!(
                    "[DuplexTeamAgent] worker {} follow-up stream error: {}",
                    context.worker_task_id,
                    error.message()
                );
                break;
            }
        }
    }
}

/// Routes duplex supervisor agent-card tool calls into the team's P2P manager.
struct P2PDuplexDispatch {
    // Read-locked for dispatch: `execute_single_tool_call` only reads the
    // manager, and parallel tool calls must be able to hold the guard across
    // their worker awaits instead of serializing behind a Mutex.
    p2p: Arc<tokio::sync::RwLock<P2PAbilityManager>>,
}

#[async_trait]
impl DuplexAgentToolDispatch for P2PDuplexDispatch {
    async fn dispatch_agent_tool(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Option<ToolExecutionEntry> {
        let p2p = self.p2p.read().await;
        if !p2p.has_agent_card(&tool_call.name) {
            return None;
        }
        let entry = match p2p.execute_single_tool_call(tool_call, session, tag).await {
            Ok(entry) => entry,
            Err(error) => {
                let message = error.inner().message().to_string();
                let call_id = tool_call.id.as_deref().unwrap_or("");
                ToolExecutionEntry {
                    result: json!({"error": message}),
                    tool_message: Some(ToolMessage::new(call_id, &message)),
                }
            }
        };
        // The worker parked its real T for the placeholder scan. When the
        // supervisor consumed the result normally, remove the parked copy so it
        // cannot be replayed by a later scan. If this future was dropped (the
        // old turn was superseded), the parked copy remains.
        if entry.result.get("error").is_none() {
            if let Some(call_id) = tool_call.id.as_deref() {
                let base_session = session
                    .and_then(|session| session.get_state(team_metadata::AGENT_SESSION_ID))
                    .and_then(|value| value.as_str().map(str::to_string))
                    .filter(|value| !value.trim().is_empty());
                if let Some(base_session) = base_session {
                    InFlightCompletedToolStore::remove_tool(&base_session, call_id);
                }
            }
        }
        Some(entry)
    }
}

/// A `BaseAgent` adapter around a shared `DuplexReActAgent`.
///
/// Supervisor and worker variants differ only in the communicable mixin and
/// P2P dispatch state; see the module docs.
pub struct DuplexTeamAgent {
    inner: Arc<DuplexReActAgent>,
    /// Present for supervisor turns (team runtime auto-binds it); absent for
    /// P2P workers, which only receive/respond.
    comm: Option<CommunicableAgent>,
    /// Supervisor-only P2P dispatcher. `refresh_link` is called before each
    /// turn so the manager sees the runtime-bound `CommunicableAgent`.
    /// Reads (dispatch) may run concurrently; only the link refresh writes.
    p2p: Option<Arc<tokio::sync::RwLock<P2PAbilityManager>>>,
    /// Duplex uses its own prompt loop; this placeholder keeps the `BaseAgent`
    /// accessor contract without calling `DuplexReActAgent::prompt_builder`
    /// (which panics by design).
    prompt: SystemPromptBuilder,
    /// P3: workers emit progress / register for steer+cancel; supervisors do
    /// neither.
    is_worker: bool,
    progress: DuplexProgressMode,
    progress_sink: Arc<dyn DuplexProgressSink>,
}

impl DuplexTeamAgent {
    /// Build a supervisor turn adapter (P2P dispatch + communicable mixin).
    pub async fn new_supervisor(
        card: AgentCard,
        runtime_config: ReactRuntimeConfig,
        context_engine_config: Option<crate::context::context_engine_config::ContextEngineConfig>,
    ) -> Result<Self, BaseError> {
        let inner = DuplexReActAgent::new(card, runtime_config, context_engine_config).await?;
        // The supervisor may plan several agent-card tool calls in one model
        // response; execute them concurrently so independent workers overlap.
        inner.set_parallel_tool_execution_enabled_shared(true);
        // Merge a late real T into the running turn before its next model call
        // (AUTO in-window merge); unmerged entries fall back to `U*` at commit.
        inner
            .register_rail_shared(Box::new(
                crate::duplexagent::react::late_tool_result_merge_rail::LateToolResultMergeRail::new(
                    inner.context_engine(),
                ),
            ))
            .await?;
        Ok(Self {
            inner,
            comm: Some(CommunicableAgent::new()),
            p2p: None,
            prompt: SystemPromptBuilder::new(),
            is_worker: false,
            progress: DuplexProgressMode::Off,
            progress_sink: default_progress_sink(),
        })
    }

    /// Supervisor adapter with P2P worker cards pre-registered on both the
    /// duplex tool list and the P2P manager.
    pub async fn new_supervisor_with_workers(
        card: AgentCard,
        runtime_config: ReactRuntimeConfig,
        context_engine_config: Option<crate::context::context_engine_config::ContextEngineConfig>,
        workers: &[AgentCard],
        max_parallel_sub_agents: usize,
    ) -> Result<Self, BaseError> {
        let mut agent = Self::new_supervisor(card, runtime_config, context_engine_config).await?;
        agent
            .attach_p2p_workers(workers, max_parallel_sub_agents)
            .await?;
        Ok(agent)
    }

    /// Build a P2P worker adapter (no communicable mixin).
    pub async fn new_worker(
        card: AgentCard,
        runtime_config: ReactRuntimeConfig,
        context_engine_config: Option<crate::context::context_engine_config::ContextEngineConfig>,
    ) -> Result<Self, BaseError> {
        let inner = DuplexReActAgent::new(card, runtime_config, context_engine_config).await?;
        Ok(Self {
            inner,
            comm: None,
            p2p: None,
            prompt: SystemPromptBuilder::new(),
            is_worker: true,
            progress: DuplexProgressMode::Steps,
            progress_sink: default_progress_sink(),
        })
    }

    /// Wrap an already-built duplex agent (the provider factory should capture
    /// this `Arc`; `DuplexReActAgent::new` is async, `AgentFactory` is sync).
    pub fn from_arc(inner: Arc<DuplexReActAgent>, supervisor: bool) -> Self {
        Self::from_arc_with_p2p(inner, supervisor, None)
    }

    /// [`Self::from_arc`] carrying the template supervisor's P2P dispatch
    /// state. The factory must capture the same `Arc` returned by
    /// [`Self::p2p_handle`] so every runtime-created wrapper refreshes the
    /// dispatch link with its own bound `CommunicableAgent` (P2.1/P2.2).
    pub fn from_arc_with_p2p(
        inner: Arc<DuplexReActAgent>,
        supervisor: bool,
        p2p: Option<Arc<tokio::sync::RwLock<P2PAbilityManager>>>,
    ) -> Self {
        if supervisor {
            // Prebuilt supervisors come through this path; keep the
            // tool-batch parallelism in step with `new_supervisor`.
            inner.set_parallel_tool_execution_enabled_shared(true);
        }
        Self {
            inner,
            comm: supervisor.then(CommunicableAgent::new),
            p2p: if supervisor { p2p } else { None },
            prompt: SystemPromptBuilder::new(),
            is_worker: !supervisor,
            progress: if supervisor {
                DuplexProgressMode::Off
            } else {
                DuplexProgressMode::Steps
            },
            progress_sink: default_progress_sink(),
        }
    }

    /// Select the worker progress level (`off` / `steps` / `tokens`).
    pub fn with_progress(mut self, progress: DuplexProgressMode) -> Self {
        self.progress = progress;
        self
    }

    /// Replace the progress sink (tests / hosts that route events elsewhere).
    pub fn with_progress_sink(mut self, sink: Arc<dyn DuplexProgressSink>) -> Self {
        self.progress_sink = sink;
        self
    }

    /// Shared P2P dispatch state installed by [`Self::attach_p2p_workers`].
    /// Hosts capture it when pre-building a supervisor for a sync
    /// [`AgentFactory`](crate::single_agent::base::AgentFactory).
    pub fn p2p_handle(&self) -> Option<Arc<tokio::sync::RwLock<P2PAbilityManager>>> {
        self.p2p.clone()
    }

    /// Register P2P worker cards on both tool surfaces and install the
    /// agent-card dispatch hook. Supervisor-only (needs the communicable mixin).
    pub async fn attach_p2p_workers(
        &mut self,
        workers: &[AgentCard],
        max_parallel_sub_agents: usize,
    ) -> Result<(), BaseError> {
        let Some(comm) = self.comm.clone() else {
            return Err(build_error(
                StatusCode::Error,
                "P2P workers require a duplex supervisor (no communicable mixin)",
            ));
        };
        let p2p = Arc::new(tokio::sync::RwLock::new(
            P2PAbilityManager::with_max_parallel_sub_agents(comm, max_parallel_sub_agents.max(1)),
        ));
        {
            let mut manager = p2p.write().await;
            for worker in workers {
                manager.add(worker.clone());
            }
        }
        let duplex_manager = self.inner.duplex_ability_manager();
        for worker in workers {
            duplex_manager.add_agent_card(worker.clone());
        }
        duplex_manager.set_agent_dispatch(Some(Arc::new(P2PDuplexDispatch {
            p2p: Arc::clone(&p2p),
        })));
        self.p2p = Some(p2p);
        Ok(())
    }

    pub fn inner(&self) -> &Arc<DuplexReActAgent> {
        &self.inner
    }

    /// `&self` invocation used by concurrent turns. `DuplexReActAgent`'s
    /// controller supports parallel sessions, so two turns can share one agent.
    pub async fn invoke_shared(&self, inputs: Value, session: Session) -> Result<Value, BaseError> {
        // The runtime binds `comm` when the provider is created; refresh the
        // P2P manager's snapshot before this turn so agent-card dispatch sends
        // through the bound supervisor.
        if let (Some(p2p), Some(comm)) = (&self.p2p, &self.comm) {
            p2p.write().await.refresh_link(comm.clone());
        }
        // P5: the duplex turn executor stamps `team.turnId` into the team
        // message. Move it onto the session state (the P2P dispatcher reads it
        // from there) and keep it out of the model-visible inputs.
        let mut inputs = inputs;
        attach_turn_metadata_from_inputs(&mut inputs, &session);
        if self.is_worker {
            return self.invoke_worker(inputs, session).await;
        }
        let output = self.inner.invoke_controller(inputs, &session).await?;
        Ok(ControllerOutputConverter::to_invoke_result(Some(&output)))
    }

    /// P3 worker path: register for steer/cancel, optionally stream progress,
    /// and always return the single-result P2P contract.
    async fn invoke_worker(&self, inputs: Value, session: Session) -> Result<Value, BaseError> {
        let user_query = inputs
            .get("query")
            .and_then(Value::as_str)
            .map(str::to_string);
        let context = Arc::new(WorkerContext::from_session(
            &session,
            self.card().id(),
            user_query,
            self.progress,
            Arc::clone(&self.progress_sink),
        ));
        let registration =
            WorkerRegistration::register(Arc::clone(&self.inner), Arc::clone(&context));
        let cancel = registration.cancel.clone();

        let (result, terminal_emitted) = if self.progress == DuplexProgressMode::Off {
            let result = tokio::select! {
                result = self.inner.invoke_controller(inputs, &session) => {
                    result.map(|output| {
                        ControllerOutputConverter::to_invoke_result(Some(&output))
                    })
                }
                _ = cancel.cancelled() => Err(cancelled_error(&context.worker_task_id)),
            };
            (result, false)
        } else {
            self.invoke_worker_streaming(inputs, &session, &context, &cancel)
                .await
        };

        let status = match &result {
            Ok(_) => "completed",
            Err(_) if cancel.is_cancelled() => "cancelled",
            Err(_) => "failed",
        };
        if let Ok(value) = &result {
            let delivery = park_worker_result(&context, value);
            log::debug!(
                "[duplex-worker] result delivery={} worker={} turn={:?}",
                delivery.as_str(),
                context.worker_task_id,
                context.turn_id
            );
        }
        if self.progress != DuplexProgressMode::Off && !terminal_emitted {
            context
                .sink
                .emit(context.event("terminal", json!({"status": status})))
                .await;
        }
        registration.finish(status);
        // Workers run on a per-dispatch session now; release its controller
        // and checkpointer state so repeated turns do not accumulate one
        // session per dispatch.
        self.inner.release_session(session.get_session_id()).await;
        result
    }

    /// Streaming worker path (progress != off): drains the controller stream,
    /// maps frames to `AGENT_PROGRESS`, and rebuilds the same single result
    /// `invoke_controller` would return. Returns whether a terminal event was
    /// already emitted by the stream.
    async fn invoke_worker_streaming(
        &self,
        inputs: Value,
        session: &Session,
        context: &WorkerContext,
        cancel: &CancellationToken,
    ) -> (Result<Value, BaseError>, bool) {
        let mut stream = match self
            .inner
            .stream_via_controller(inputs, session, None)
            .await
        {
            Ok(stream) => stream,
            Err(error) => return (Err(error), false),
        };
        let mut chunks = Vec::new();
        let mut terminal_emitted = false;
        loop {
            let next = tokio::select! {
                _ = cancel.cancelled() => {
                    return (Err(cancelled_error(&context.worker_task_id)), terminal_emitted);
                }
                frame = stream.next_frame() => frame,
            };
            match next {
                Ok(Some(frame)) => {
                    let mut terminal = false;
                    if let Some((stage, payload)) = progress_for_frame(context.progress, &frame) {
                        if stage == "terminal" {
                            terminal_emitted = true;
                            terminal = true;
                        }
                        context.sink.emit(context.event(stage, payload)).await;
                    }
                    chunks.push(frame.into_chunk());
                    // The controller's task_completion frame is the worker's
                    // last frame. In parallel mode the session-level completion
                    // signal is intentionally skipped, so the underlying stream
                    // may never close; waiting for `Ok(None)` would leave the
                    // P2P response future unresolved and the supervisor would
                    // time out. Stop at the terminal frame instead.
                    if terminal {
                        break;
                    }
                }
                Ok(None) => break,
                Err(error) => return (Err(error), terminal_emitted),
            }
        }
        let output = ControllerOutput::new(EventType::TaskCompletion.as_str(), chunks);
        (
            Ok(ControllerOutputConverter::to_invoke_result(Some(&output))),
            terminal_emitted,
        )
    }

    /// Deliver an additional input to a running supervisor turn (P2.4).
    ///
    /// Opens a **second parallel stream** on the supervisor's session, which
    /// (a) publishes the input through the same controller path a new query
    /// takes and (b) pins a session stream ref so the first turn's completion
    /// cleans up only its own task — not the whole session, which would drop
    /// this input's queued task. The turn's chunks are drained in the
    /// background; P4's turn registry takes over result routing.
    pub async fn send_input(&self, inputs: Value, session: &Session) -> Result<(), BaseError> {
        let stream = self
            .inner
            .stream_via_controller(inputs, session, None)
            .await?;
        spawn_stream_drain(stream);
        Ok(())
    }
}

/// Deliver an input to a pre-built duplex supervisor's session (P5 `sendInput`).
/// Opens the same parallel stream `DuplexTeamAgent::send_input` uses.
pub async fn send_input_to_duplex_agent(
    agent: &DuplexReActAgent,
    agent_id: &str,
    session_id: &str,
    turn_id: Option<&str>,
    inputs: Value,
) -> Result<(), BaseError> {
    let session = Session::with_agent(Some(session_id), agent_id);
    if let Some(turn_id) = turn_id.filter(|id| !id.trim().is_empty()) {
        let mut state = HashMap::new();
        state.insert(
            team_metadata::TURN_ID.to_string(),
            Value::String(turn_id.to_string()),
        );
        session.update_state(&state)?;
    }
    let stream = agent.stream_via_controller(inputs, &session, None).await?;
    spawn_stream_drain(stream);
    Ok(())
}

/// Cancel every live P3 worker whose `team.turnId` matches (P5 `cancelTurn`
/// hook). Returns the number of workers cancelled.
pub async fn cancel_duplex_workers_for_turn(turn_id: &str) -> usize {
    let worker_ids: Vec<String> = list_duplex_workers()
        .into_iter()
        .filter(|worker| worker.turn_id.as_deref() == Some(turn_id))
        .map(|worker| worker.worker_task_id)
        .collect();
    let mut cancelled = 0;
    for worker_id in worker_ids {
        match cancel_worker(&worker_id).await {
            Ok(true) => cancelled += 1,
            Ok(false) => {}
            Err(error) => log::warn!(
                "[DuplexTeamAgent] cancel worker {} for turn {} failed: {}",
                worker_id,
                turn_id,
                error.message()
            ),
        }
    }
    cancelled
}

/// Drain a duplex controller stream in the background (turn results are
/// delivered through events/`invoke`, not this stream).
fn spawn_stream_drain(mut stream: crate::duplexagent::duplex_controller::ParallelControllerStream) {
    tokio::spawn(async move {
        loop {
            match stream.next().await {
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(error) => {
                    log::warn!(
                        "[DuplexTeamAgent] background input stream ended with error: {}",
                        error.message()
                    );
                    break;
                }
            }
        }
    });
}

/// Move the P5 reserved `team.turnId` input key onto the session state.
fn attach_turn_metadata_from_inputs(inputs: &mut Value, session: &Session) {
    let Some(object) = inputs.as_object_mut() else {
        return;
    };
    let Some(turn_id) = object
        .remove(team_metadata::TURN_ID)
        .and_then(|value| value.as_str().map(str::to_string))
        .filter(|id| !id.is_empty())
    else {
        return;
    };
    let mut state = HashMap::new();
    state.insert(team_metadata::TURN_ID.to_string(), Value::String(turn_id));
    if let Err(error) = session.update_state(&state) {
        log::warn!(
            "[DuplexTeamAgent] failed to attach turn metadata to session {}: {}",
            session.get_session_id(),
            error.message()
        );
    }
}

#[async_trait]
impl BaseAgent for DuplexTeamAgent {
    fn card(&self) -> &AgentCard {
        BaseAgent::card(&*self.inner)
    }

    fn ability_manager(&self) -> &BaseAbilityManager {
        BaseAgent::ability_manager(&*self.inner)
    }

    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
        // The duplex manager is shared with the controller; late registration
        // uses the shared APIs (`add_agent_card`/`add_tool_shared`) instead.
        unimplemented!(
            "DuplexTeamAgent does not expose a mutable BaseAbilityManager; \
             use the shared duplex registration APIs"
        )
    }

    fn prompt_builder(&self) -> &SystemPromptBuilder {
        &self.prompt
    }

    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
        &mut self.prompt
    }

    async fn register_rail(&mut self, rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
        self.inner.register_rail_shared(rail).await
    }

    async fn invoke(
        &mut self,
        inputs: Value,
        session: Option<Session>,
    ) -> Result<Value, BaseError> {
        let session = session.unwrap_or_else(|| Session::with_agent(None, self.card().id()));
        self.invoke_shared(inputs, session).await
    }

    fn stream(
        self: Box<Self>,
        _inputs: Value,
        _session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        // Real duplex streaming is the inherent `stream_via_controller`
        // (`ParallelControllerStream`), not the `BaseAgent` chunk stream.
        Box::pin(futures::stream::empty())
    }

    fn agent_callback_manager(&self) -> &AgentCallbackManager {
        BaseAgent::agent_callback_manager(&*self.inner)
    }

    async fn configure(&mut self, config: Value) -> Result<(), BaseError> {
        self.inner.configure_shared(config).await
    }

    fn get_config(&self) -> Value {
        BaseAgent::get_config(&*self.inner)
    }

    fn mixin_state_mut(&mut self) -> Option<&mut dyn Any> {
        self.comm.as_mut().map(|comm| comm as &mut dyn Any)
    }

    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        BaseAgent::fire_callback_event(&*self.inner, event, ctx)
    }
}

#[cfg(test)]
mod tests;
