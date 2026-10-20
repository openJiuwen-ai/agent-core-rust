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
use crate::duplexagent::duplex_ability_manager::DuplexAgentToolDispatch;
use crate::duplexagent::duplex_controller::StreamFrame;
use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
use crate::models::message::ToolMessage;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::models::tool_call::ToolCall;
use crate::multi_agent::team_runtime::CommunicableAgent;
use crate::multi_agent::teams::hierarchical_msgbus::P2PAbilityManager;
use crate::multi_agent_bridge::{self, team_metadata, TeamEvent, TeamEventPayload};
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

/// How much progress a duplex worker reports (P3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DuplexProgressMode {
    /// No progress events (single-result contract only).
    Off,
    /// Tool / status / terminal events; token deltas are suppressed.
    #[default]
    Steps,
    /// Steps plus token-level `llm` deltas.
    Tokens,
}

impl DuplexProgressMode {
    /// Parse the wire spelling (`off` / `steps` / `tokens`).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "steps" => Some(Self::Steps),
            "tokens" => Some(Self::Tokens),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Steps => "steps",
            Self::Tokens => "tokens",
        }
    }
}

/// Sink for duplex worker progress. The default forwards to the process-global
/// team callback framework ([`multi_agent_bridge::events`]) as
/// [`TeamEvent::AgentProgress`]; tests inject a recorder.
#[async_trait]
pub trait DuplexProgressSink: Send + Sync {
    async fn emit(&self, event: Value);
}

/// Default sink: `AGENT_PROGRESS` through the team callback framework.
struct BridgeProgressSink;

#[async_trait]
impl DuplexProgressSink for BridgeProgressSink {
    async fn emit(&self, event: Value) {
        forward_progress_event_to_team_events(&event).await;
    }
}

/// Forward one `AGENT_PROGRESS` JSON event to the process team callback
/// framework. Public so FFI hosts can wrap the default sink (JNI also sends
/// the event to its Java listener).
pub async fn forward_progress_event_to_team_events(event: &Value) {
    let Some(events) = multi_agent_bridge::events() else {
        return;
    };
    let mut payload = TeamEventPayload::new();
    if let Value::Object(map) = event {
        for (key, value) in map {
            payload.insert(key.clone(), value.clone());
        }
    }
    events.emit(TeamEvent::AgentProgress, payload).await;
}

static GLOBAL_PROGRESS_SINK: OnceLock<StdMutex<Option<Arc<dyn DuplexProgressSink>>>> =
    OnceLock::new();

/// Install (or clear) a process-wide progress sink used by newly built duplex
/// agents. Per-agent [`DuplexTeamAgent::with_progress_sink`] still wins.
pub fn set_global_progress_sink(sink: Option<Arc<dyn DuplexProgressSink>>) {
    let slot = GLOBAL_PROGRESS_SINK.get_or_init(|| StdMutex::new(None));
    *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = sink;
}

fn default_progress_sink() -> Arc<dyn DuplexProgressSink> {
    GLOBAL_PROGRESS_SINK
        .get_or_init(|| StdMutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .unwrap_or_else(|| Arc::new(BridgeProgressSink))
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
    session_id: String,
    started_at_ms: i64,
    progress: DuplexProgressMode,
    sink: Arc<dyn DuplexProgressSink>,
    seq: AtomicU64,
}

impl WorkerContext {
    fn from_session(
        session: &Session,
        agent_id: &str,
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
            session_id: session.get_session_id().to_string(),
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
    let session = Session::with_agent(
        Some(&handle.context.session_id),
        &handle.context.agent_id,
    );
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

/// Map one controller stream frame to an `AGENT_PROGRESS` stage/payload pair
/// (P3.3). `Steps` drops token deltas; `Tokens` keeps them.
fn progress_for_frame(
    mode: DuplexProgressMode,
    frame: &StreamFrame,
) -> Option<(&'static str, Value)> {
    if mode == DuplexProgressMode::Off {
        return None;
    }
    match frame {
        StreamFrame::Raw(schema) => match schema.type_.as_str() {
            "agent_stream_event" => {
                let event_type = schema.payload.get("type").and_then(Value::as_str)?;
                let payload = schema
                    .payload
                    .get("payload")
                    .cloned()
                    .unwrap_or(Value::Null);
                match event_type {
                    "TOOL_CALL_START" | "TOOL_CALL_END" => Some(("tool_call", payload)),
                    "TOOL_RESULT_START" | "TOOL_RESULT_END" => {
                        Some(("tool_result", payload))
                    }
                    "MODEL_CALL_START" | "MODEL_CALL_END" | "AGENT_START"
                    | "AGENT_END" => Some((
                        "status",
                        json!({"event": event_type, "payload": payload}),
                    )),
                    // The controller's task_completion/task_failed chunk is
                    // the authoritative terminal below; AGENT_RESULT is a
                    // status signal to avoid duplicate terminal events.
                    "AGENT_RESULT" => Some((
                        "status",
                        json!({"event": event_type, "payload": payload}),
                    )),
                    "TEXT_BLOCK_DELTA" | "TOOL_RESULT_TEXT_DELTA"
                        if mode == DuplexProgressMode::Tokens =>
                    {
                        Some(("llm", payload))
                    }
                    _ => None,
                }
            }
            "llm_output" | "llm_reasoning" if mode == DuplexProgressMode::Tokens => {
                Some(("llm", schema.payload.clone()))
            }
            _ => None,
        },
        StreamFrame::Chunk(chunk) => {
            let payload = serde_json::to_value(&chunk.controller_payload)
                .unwrap_or(Value::Null);
            match chunk.controller_payload.type_.as_str() {
                "task_completion" => Some(("terminal", json!({"status": "completed"}))),
                "task_failed" => Some(("terminal", json!({"status": "failed", "payload": payload}))),
                "task_interaction" => Some((
                    "terminal",
                    json!({"status": "input_required", "payload": payload}),
                )),
                "processing" => Some(("partial", payload)),
                "llm_output" | "llm_reasoning"
                    if mode == DuplexProgressMode::Tokens =>
                {
                    Some(("llm", payload))
                }
                "all_tasks_processed" => None,
                _ => None,
            }
        }
    }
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
    p2p: Arc<tokio::sync::Mutex<P2PAbilityManager>>,
}

#[async_trait]
impl DuplexAgentToolDispatch for P2PDuplexDispatch {
    async fn dispatch_agent_tool(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Option<ToolExecutionEntry> {
        let p2p = self.p2p.lock().await;
        if !p2p.has_agent_card(&tool_call.name) {
            return None;
        }
        Some(
            match p2p
                .execute_single_tool_call(tool_call, session, tag)
                .await
            {
                Ok(entry) => entry,
                Err(error) => {
                    let message = error.inner().message().to_string();
                    let call_id = tool_call.id.as_deref().unwrap_or("");
                    ToolExecutionEntry {
                        result: json!({"error": message}),
                        tool_message: Some(ToolMessage::new(call_id, &message)),
                    }
                }
            },
        )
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
    p2p: Option<Arc<tokio::sync::Mutex<P2PAbilityManager>>>,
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
        p2p: Option<Arc<tokio::sync::Mutex<P2PAbilityManager>>>,
    ) -> Self {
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
    pub fn p2p_handle(&self) -> Option<Arc<tokio::sync::Mutex<P2PAbilityManager>>> {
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
        let p2p = Arc::new(tokio::sync::Mutex::new(
            P2PAbilityManager::with_max_parallel_sub_agents(
                comm,
                max_parallel_sub_agents.max(1),
            ),
        ));
        {
            let mut manager = p2p.lock().await;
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
    pub async fn invoke_shared(
        &self,
        inputs: Value,
        session: Session,
    ) -> Result<Value, BaseError> {
        // The runtime binds `comm` when the provider is created; refresh the
        // P2P manager's snapshot before this turn so agent-card dispatch sends
        // through the bound supervisor.
        if let (Some(p2p), Some(comm)) = (&self.p2p, &self.comm) {
            p2p.lock().await.refresh_link(comm.clone());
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
    async fn invoke_worker(
        &self,
        inputs: Value,
        session: Session,
    ) -> Result<Value, BaseError> {
        let context = Arc::new(WorkerContext::from_session(
            &session,
            self.card().id(),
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
        if self.progress != DuplexProgressMode::Off && !terminal_emitted {
            context
                .sink
                .emit(context.event("terminal", json!({"status": status})))
                .await;
        }
        registration.finish(status);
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
                    if let Some((stage, payload)) = progress_for_frame(context.progress, &frame) {
                        if stage == "terminal" {
                            terminal_emitted = true;
                        }
                        context.sink.emit(context.event(stage, payload)).await;
                    }
                    chunks.push(frame.into_chunk());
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
    let stream = agent
        .stream_via_controller(inputs, &session, None)
        .await?;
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
    state.insert(
        team_metadata::TURN_ID.to_string(),
        Value::String(turn_id),
    );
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
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::Duration;

    use futures::StreamExt;
    use serde_json::json;

    use crate::controller::schema::controller_output::ControllerOutputPayload;
    use crate::controller::schema::data_frame::DataFrame;
    use crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor;
    use crate::multi_agent::team_runtime::TeamRuntime;
    use crate::multi_agent_bridge::{TeamAgentExecutor, TeamEvent, TeamEventPayload, TeamEvents};
    use crate::runner::duplex_turns::{
        DuplexTurnContext, DuplexTurnExecutor, DuplexTurnRegistry, DuplexTurnStartRequest,
    };
    use crate::runner::ResourceMgr;
    use crate::session::stream::StreamMode;
    use crate::session::{SessionApi, TaskScopedAgentSessionApi};
    use crate::single_agent::react_agent_config::ReActAgentConfig;
    use tokio::sync::RwLock as TokioRwLock;

    fn runtime_config() -> ReactRuntimeConfig {
        let mut rc = ReActAgentConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        ReactRuntimeConfig::new(rc, "system prompt")
    }

    fn card(id: &str) -> AgentCard {
        AgentCard::new(id, id, "duplex team agent")
    }

    struct EchoExecutor {
        sessions: Arc<Mutex<Vec<String>>>,
        delay: Duration,
    }

    #[async_trait]
    impl DuplexTaskExecutor for EchoExecutor {
        async fn execute_ability(
            &self,
            _task_id: &str,
            session: Arc<TaskScopedAgentSessionApi>,
        ) -> Result<Vec<crate::controller::schema::controller_output::ControllerOutputChunk>, String>
        {
            self.sessions
                .lock()
                .expect("sessions lock")
                .push(session.session_id().to_string());
            tokio::time::sleep(self.delay).await;
            Ok(vec![
                crate::controller::schema::controller_output::ControllerOutputChunk::new(
                    0,
                    ControllerOutputPayload::task_completion(vec![DataFrame::text("echo-result")]),
                )
                .with_last_chunk(),
            ])
        }
    }

    #[tokio::test]
    async fn supervisor_exposes_communicable_mixin_and_worker_does_not() {
        let mut supervisor = DuplexTeamAgent::new_supervisor(card("sup"), runtime_config(), None)
            .await
            .expect("supervisor builds");
        let state = supervisor.mixin_state_mut().expect("mixin state");
        assert!(
            state.downcast_mut::<CommunicableAgent>().is_some(),
            "supervisor must expose CommunicableAgent for TeamRuntime auto-bind"
        );

        let mut worker = DuplexTeamAgent::new_worker(card("worker"), runtime_config(), None)
            .await
            .expect("worker builds");
        assert!(
            worker.mixin_state_mut().is_none(),
            "workers do not need the communicable mixin"
        );
    }

    #[tokio::test]
    async fn invoke_result_and_stream_share_the_controller_path() {
        let agent = DuplexTeamAgent::new_supervisor(card("sup"), runtime_config(), None)
            .await
            .expect("agent builds");
        let seen = Arc::new(Mutex::new(Vec::new()));
        agent
            .inner()
            .controller()
            .add_task_executor(
                "react",
                Arc::new(EchoExecutor {
                    sessions: Arc::clone(&seen),
                    delay: Duration::ZERO,
                }),
            )
            .await;

        let value = agent
            .invoke_shared(json!({"query": "hi"}), Session::new(Some("turn-invoke")))
            .await
            .expect("invoke");
        assert!(
            value.to_string().contains("echo-result"),
            "invoke result carries the controller output: {value}"
        );

        let mut frames = agent
            .inner()
            .stream_via_controller(
                json!({"query": "hi"}),
                &Session::new(Some("turn-stream")),
                Some(vec![StreamMode::Output]),
            )
            .await
            .expect("stream opens");
        let mut chunks = Vec::new();
        loop {
            match frames.next().await {
                Ok(Some(chunk)) => chunks.push(chunk),
                Ok(None) => break,
                Err(error) => panic!("duplex stream error: {}", error.message()),
            }
        }
        assert!(
            chunks.iter().any(|chunk| serde_json::to_string(chunk)
                .unwrap_or_default()
                .contains("echo-result")),
            "stream exposes the controller output: {chunks:?}"
        );

        let sessions = seen.lock().expect("sessions lock").clone();
        assert!(sessions.contains(&"turn-invoke".to_string()));
        assert!(sessions.contains(&"turn-stream".to_string()));
    }

    #[tokio::test]
    async fn prebuilt_duplex_agent_fits_a_sync_agent_factory() {
        // `DuplexReActAgent::new` is async, but `AgentFactory` is sync. Build
        // the agent once, then let the sync factory clone the Arc into a fresh
        // wrapper per call (the P0.2 provider workaround).
        let inner = DuplexReActAgent::new(card("sup"), runtime_config(), None)
            .await
            .expect("duplex agent builds");
        let factory: crate::single_agent::base::AgentFactory = {
            let inner = Arc::clone(&inner);
            Arc::new(move || Box::new(DuplexTeamAgent::from_arc(Arc::clone(&inner), true)))
        };

        let mut first = factory();
        let mut second = factory();
        assert!(first
            .mixin_state_mut()
            .and_then(|state| state.downcast_mut::<CommunicableAgent>())
            .is_some());
        assert!(second
            .mixin_state_mut()
            .and_then(|state| state.downcast_mut::<CommunicableAgent>())
            .is_some());
    }

    #[tokio::test]
    async fn concurrent_turns_on_one_duplex_agent_are_isolated() {
        let agent = Arc::new(
            DuplexTeamAgent::new_supervisor(card("sup"), runtime_config(), None)
                .await
                .expect("agent builds"),
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        agent
            .inner()
            .controller()
            .add_task_executor(
                "react",
                Arc::new(EchoExecutor {
                    sessions: Arc::clone(&seen),
                    delay: Duration::from_millis(50),
                }),
            )
            .await;

        let first = {
            let agent = Arc::clone(&agent);
            async move {
                agent
                    .invoke_shared(json!({"query": "q1"}), Session::new(Some("conv#turn-1")))
                    .await
            }
        };
        let second = {
            let agent = Arc::clone(&agent);
            async move {
                agent
                    .invoke_shared(json!({"query": "q2"}), Session::new(Some("conv#turn-2")))
                    .await
            }
        };
        let (first_result, second_result) = tokio::join!(first, second);
        first_result.expect("first turn");
        second_result.expect("second turn");

        let mut sessions = seen.lock().expect("sessions lock").clone();
        sessions.sort();
        assert_eq!(
            sessions,
            vec!["conv#turn-1".to_string(), "conv#turn-2".to_string()],
            "per-turn sessions of one conversation stay isolated"
        );
    }

    #[tokio::test]
    async fn worker_invoke_returns_a_single_result() {
        let agent = DuplexTeamAgent::new_worker(card("worker"), runtime_config(), None)
            .await
            .expect("worker builds");
        let seen = Arc::new(Mutex::new(Vec::new()));
        agent
            .inner()
            .controller()
            .add_task_executor(
                "react",
                Arc::new(EchoExecutor {
                    sessions: Arc::clone(&seen),
                    delay: Duration::ZERO,
                }),
            )
            .await;

        let value = agent
            .invoke_shared(
                json!({"query": "worker task"}),
                Session::new(Some("worker-turn")),
            )
            .await
            .expect("worker invoke");
        assert!(value.to_string().contains("echo-result"));
        assert_eq!(
            seen.lock().expect("sessions lock").as_slice(),
            ["worker-turn".to_string()]
        );
    }

    /// End-to-end P0.4: a `HierarchicalMsgbusTeam` dispatches a turn through
    /// the global runner bridge to the duplex supervisor wrapper; the wrapper's
    /// controller runs a fake executor and returns the result to the team.
    #[tokio::test]
    async fn duplex_supervisor_answers_a_team_turn_end_to_end() {
        use crate::multi_agent::team::BaseTeam;
        use crate::multi_agent::teams::{HierarchicalMsgbusTeam, HierarchicalTeamConfig};
        use crate::multi_agent::TeamCard;

        let _ = crate::runner::Runner::global();
        let supervisor_id = "duplex-sup-e2e";
        let inner = DuplexReActAgent::new(card(supervisor_id), runtime_config(), None)
            .await
            .expect("duplex supervisor builds");
        let seen = Arc::new(Mutex::new(Vec::new()));
        inner
            .controller()
            .add_task_executor(
                "react",
                Arc::new(EchoExecutor {
                    sessions: Arc::clone(&seen),
                    delay: Duration::ZERO,
                }),
            )
            .await;
        let factory: crate::single_agent::base::AgentFactory = {
            let inner = Arc::clone(&inner);
            Arc::new(move || Box::new(DuplexTeamAgent::from_arc(Arc::clone(&inner), true)))
        };

        let team_card = TeamCard::new("duplex-team-e2e", "duplex-team-e2e", "duplex e2e");
        let mut team = HierarchicalMsgbusTeam::new(
            team_card,
            HierarchicalTeamConfig::new(card(supervisor_id)),
        );
        team.add_agent(card(supervisor_id), factory)
            .await
            .expect("register duplex supervisor");

        let result = team
            .invoke_shared(json!({"conversation_id": "conv-e2e"}), None, Some(5.0))
            .await
            .expect("team turn");
        assert!(
            result.to_string().contains("echo-result"),
            "team returns the duplex supervisor result: {result}"
        );
        assert_eq!(
            seen.lock().expect("sessions lock").as_slice(),
            ["conv-e2e".to_string()],
            "team session reaches the duplex controller"
        );
    }

    struct StubExecutor {
        calls: Arc<Mutex<Vec<(String, Option<String>)>>>,
        response: Value,
    }

    #[async_trait]
    impl TeamAgentExecutor for StubExecutor {
        async fn run_agent(
            &self,
            agent_id: &str,
            _inputs: Value,
            session: Option<Session>,
        ) -> Result<Value, BaseError> {
            self.calls.lock().expect("calls lock").push((
                agent_id.to_string(),
                session
                    .as_ref()
                    .map(|session| session.get_session_id().to_string()),
            ));
            Ok(self.response.clone())
        }
    }

    struct StubEvents;

    #[async_trait]
    impl TeamEvents for StubEvents {
        async fn emit(&self, _event: TeamEvent, _payload: TeamEventPayload) {}
    }

    /// P2.1/P2.2: a duplex supervisor agent-card call reaches the team's P2P
    /// manager, which sends through the runtime to the worker executor.
    #[tokio::test]
    async fn p2p_dispatch_adapter_routes_agent_cards_through_the_team_runtime() {
        let executor = Arc::new(StubExecutor {
            calls: Arc::new(Mutex::new(Vec::new())),
            response: json!({"output": "worker-ok"}),
        });
        let runtime = TeamRuntime::new_with_ports(
            None,
            Some(Arc::clone(&executor) as Arc<dyn TeamAgentExecutor>),
            Some(Arc::new(StubEvents) as Arc<dyn TeamEvents>),
        );
        runtime
            .register_agent_with(
                card("worker"),
                Arc::new(|| panic!("provider must not be called by the stub executor")),
                Some(Arc::new(TokioRwLock::new(ResourceMgr::new()))),
            )
            .await
            .expect("register worker");

        let mut comm = CommunicableAgent::new();
        comm.bind_runtime(&runtime, "supervisor");
        let mut p2p = P2PAbilityManager::with_max_parallel_sub_agents(comm, 2);
        p2p.add(card("worker"));
        let dispatch = P2PDuplexDispatch {
            p2p: Arc::new(tokio::sync::Mutex::new(p2p)),
        };

        let session = Session::with_agent(Some("sess-1"), "supervisor");
        let entry = dispatch
            .dispatch_agent_tool(
                &ToolCall::new("c1", "worker", "{}"),
                Some(&session),
                None,
            )
            .await
            .expect("agent-card dispatch");
        assert_eq!(entry.result["output"], "worker-ok");
        assert_eq!(
            executor.calls.lock().expect("calls lock").as_slice(),
            [("worker".to_string(), Some("sess-1".to_string()))],
            "P2P dispatch reaches the worker executor on the team session"
        );
    }

    /// P2.3: the supervisor runtime config carries the model settings + system
    /// prompt directly (the duplex loop never calls `prompt_builder`).
    #[test]
    fn supervisor_runtime_config_applies_model_and_prompt() {
        let client = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        let request = ModelRequestConfig::new("test-model");
        let config = supervisor_runtime_config(&client, &request, "you are the supervisor", 7);
        assert_eq!(config.system_prompt(), "you are the supervisor");
        assert_eq!(config.react_config().max_iterations, 7);
        assert_eq!(config.react_config().model_name, "test-model");
        let embedded = config
            .react_config()
            .model_client_config
            .as_ref()
            .expect("model client config");
        assert_eq!(embedded.api_base, "https://x/v1");
        assert_eq!(embedded.api_key, "key");
    }

    /// P2.1/P2.2: a supervisor pre-built with workers keeps its P2P dispatch
    /// state when the sync factory wraps the shared inner agent; a runtime
    /// bound wrapper's invoke refreshes the link, so an agent-card call still
    /// reaches the team runtime. Plain tools stay on the duplex manager.
    #[tokio::test]
    async fn prebuilt_supervisor_keeps_p2p_dispatch_through_the_sync_factory() {
        use crate::tools::ToolCard;

        let executor = Arc::new(StubExecutor {
            calls: Arc::new(Mutex::new(Vec::new())),
            response: json!({"output": "worker-ok"}),
        });
        let runtime = TeamRuntime::new_with_ports(
            None,
            Some(Arc::clone(&executor) as Arc<dyn TeamAgentExecutor>),
            Some(Arc::new(StubEvents) as Arc<dyn TeamEvents>),
        );
        runtime
            .register_agent_with(
                card("worker"),
                Arc::new(|| panic!("provider must not be called by the stub executor")),
                Some(Arc::new(TokioRwLock::new(ResourceMgr::new()))),
            )
            .await
            .expect("register worker");

        let template = DuplexTeamAgent::new_supervisor_with_workers(
            card("sup"),
            runtime_config(),
            None,
            &[card("worker")],
            2,
        )
        .await
        .expect("supervisor builds");
        let inner = Arc::clone(template.inner());
        let p2p = template.p2p_handle().expect("P2P state");
        inner
            .controller()
            .add_task_executor(
                "react",
                Arc::new(EchoExecutor {
                    sessions: Arc::new(Mutex::new(Vec::new())),
                    delay: Duration::ZERO,
                }),
            )
            .await;
        assert!(
            p2p.lock().await.has_agent_card("worker"),
            "worker card is registered with the P2P manager"
        );
        assert!(
            !p2p.lock().await.has_agent_card("plain"),
            "ordinary tools are not agent cards"
        );
        inner
            .add_tool_shared(ToolCard::new("plain", "plain", "plain tool"))
            .await
            .expect("plain tool card");
        let tool_names: Vec<String> = AbilityManager::list_tool_info(
            inner.duplex_ability_manager(),
        )
        .into_iter()
        .map(|info| info.name)
        .collect();
        assert!(tool_names.contains(&"worker".to_string()));
        assert!(tool_names.contains(&"plain".to_string()));

        // Exactly what the sync factory body does: wrap the shared inner agent
        // and carry the P2P state into every runtime-created wrapper.
        let mut supervisor = DuplexTeamAgent::from_arc_with_p2p(
            Arc::clone(&inner),
            true,
            Some(Arc::clone(&p2p)),
        );
        // `TeamRuntime::wrap_provider` binds the mixin; simulate the same bind
        // on the runtime-created wrapper.
        supervisor
            .mixin_state_mut()
            .and_then(|state| state.downcast_mut::<CommunicableAgent>())
            .expect("supervisor mixin")
            .bind_runtime(&runtime, "supervisor");

        supervisor
            .invoke_shared(json!({"query": "hello"}), Session::new(Some("sup-turn")))
            .await
            .expect("supervisor turn");

        let entry = p2p
            .lock()
            .await
            .execute_single_tool_call(
                &ToolCall::new("c1", "worker", "{}"),
                Some(&Session::with_agent(Some("worker-sess"), "sup")),
                None,
            )
            .await
            .expect("P2P dispatch after invoke");
        assert_eq!(entry.result["output"], "worker-ok");

        // The same split through the agent's real tool-batch entry: an agent
        // card is intercepted by the dispatch hook, an ordinary tool falls
        // through to the local (DuplexAbilityManager) path.
        let ctx = crate::single_agent::rail::AgentCallbackContext::new();
        let entries = inner
            .execute_tools(
                &ctx,
                &[
                    ToolCall::new("c2", "worker", "{}"),
                    ToolCall::new("c3", "plain", "{}"),
                ],
                Some(&Session::with_agent(Some("agent-sess"), "sup")),
                None,
            )
            .await;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].result["output"], "worker-ok");
        assert_ne!(
            entries[1].result["output"], "worker-ok",
            "ordinary tools must not be routed through the P2P hook"
        );
        assert_eq!(
            executor.calls.lock().expect("calls lock").as_slice(),
            [
                ("worker".to_string(), Some("worker-sess".to_string())),
                ("worker".to_string(), Some("agent-sess".to_string())),
            ],
            "the runtime-bound wrapper's link reaches the worker executor"
        );
    }

    struct GatedExecutor {
        calls: Arc<Mutex<Vec<String>>>,
        started: Arc<tokio::sync::Semaphore>,
        release: Arc<tokio::sync::Semaphore>,
    }

    #[async_trait]
    impl DuplexTaskExecutor for GatedExecutor {
        async fn execute_ability(
            &self,
            _task_id: &str,
            session: Arc<TaskScopedAgentSessionApi>,
        ) -> Result<Vec<crate::controller::schema::controller_output::ControllerOutputChunk>, String>
        {
            self.calls
                .lock()
                .expect("calls lock")
                .push(session.session_id().to_string());
            self.started.add_permits(1);
            let permit = self
                .release
                .acquire()
                .await
                .map_err(|error| error.to_string())?;
            permit.forget();
            Ok(vec![
                crate::controller::schema::controller_output::ControllerOutputChunk::new(
                    0,
                    ControllerOutputPayload::task_completion(vec![DataFrame::text("done")]),
                )
                .with_last_chunk(),
            ])
        }
    }

    /// P2.4: `send_input` publishes an additional query onto a running
    /// supervisor turn; the controller accepts it on the same session and runs
    /// a second task without cancelling the first.
    #[tokio::test]
    async fn send_input_reaches_a_running_supervisor_turn() {
        let agent = Arc::new(
            DuplexTeamAgent::new_supervisor(card("sup"), runtime_config(), None)
                .await
                .expect("supervisor builds"),
        );
        let calls = Arc::new(Mutex::new(Vec::new()));
        let started = Arc::new(tokio::sync::Semaphore::new(0));
        let release = Arc::new(tokio::sync::Semaphore::new(0));
        agent
            .inner()
            .controller()
            .add_task_executor(
                "react",
                Arc::new(GatedExecutor {
                    calls: Arc::clone(&calls),
                    started: Arc::clone(&started),
                    release: Arc::clone(&release),
                }),
            )
            .await;

        let first = {
            let agent = Arc::clone(&agent);
            tokio::spawn(async move {
                agent
                    .invoke_shared(json!({"query": "first"}), Session::new(Some("conv-input")))
                    .await
            })
        };
        let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
            .await
            .expect("first task started")
            .expect("started semaphore");
        permit.forget();

        agent
            .send_input(
                json!({"query": "second"}),
                &Session::new(Some("conv-input")),
            )
            .await
            .expect("supervisor accepts additional input");
        // Let the first task finish so the scheduler can pick up the second
        // (parallel session queries are on by default, but the schedule loop
        // ticks once per second).
        release.add_permits(1);
        let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
            .await
            .expect("second task started")
            .expect("started semaphore");
        permit.forget();
        release.add_permits(1);

        let result = tokio::time::timeout(Duration::from_secs(10), first)
            .await
            .expect("first turn returned")
            .expect("first turn join")
            .expect("first turn");
        assert!(result.to_string().contains("done"), "{result}");
        let seen = calls.lock().expect("calls lock").clone();
        assert_eq!(
            seen,
            vec!["conv-input".to_string(), "conv-input".to_string()],
            "both inputs run on the supervisor turn's session"
        );
    }

    #[derive(Default)]
    struct RecordingProgressSink {
        events: Mutex<Vec<Value>>,
    }

    #[async_trait]
    impl DuplexProgressSink for RecordingProgressSink {
        async fn emit(&self, event: Value) {
            self.events.lock().expect("events lock").push(event);
        }
    }

    async fn worker_with_executor(
        id: &str,
        executor: Arc<dyn DuplexTaskExecutor>,
        progress: DuplexProgressMode,
        sink: Arc<RecordingProgressSink>,
    ) -> DuplexTeamAgent {
        let worker = DuplexTeamAgent::new_worker(card(id), runtime_config(), None)
            .await
            .expect("worker builds");
        worker
            .inner()
            .controller()
            .add_task_executor("react", executor)
            .await;
        worker
            .with_progress(progress)
            .with_progress_sink(sink)
    }

    fn worker_session(session_id: &str, worker_task_id: &str, turn_id: &str) -> Session {
        let session = Session::with_agent(Some(session_id), "worker");
        let mut state = HashMap::new();
        state.insert(
            team_metadata::WORKER_TASK_ID.to_string(),
            json!(worker_task_id),
        );
        state.insert(team_metadata::TURN_ID.to_string(), json!(turn_id));
        state.insert(
            team_metadata::PARENT_TOOL_CALL_ID.to_string(),
            json!("call-1"),
        );
        session.update_state(&state).expect("session state");
        session
    }

    /// P3.3 mapping table: steps keeps tool/status/terminal, tokens adds
    /// `llm`, off emits nothing.
    #[test]
    fn progress_mapping_filters_tokens_for_steps() {
        let tool_call = StreamFrame::Raw(OutputSchema::new(
            "agent_stream_event",
            0,
            json!({"type": "TOOL_CALL_START", "payload": {"tool_name": "car_control"}}),
        ));
        assert_eq!(
            progress_for_frame(DuplexProgressMode::Steps, &tool_call)
                .expect("tool_call progress")
                .0,
            "tool_call"
        );
        assert!(progress_for_frame(DuplexProgressMode::Off, &tool_call).is_none());

        let delta = StreamFrame::Raw(OutputSchema::new(
            "agent_stream_event",
            0,
            json!({"type": "TEXT_BLOCK_DELTA", "payload": {"text": "hi"}}),
        ));
        assert!(progress_for_frame(DuplexProgressMode::Steps, &delta).is_none());
        assert_eq!(
            progress_for_frame(DuplexProgressMode::Tokens, &delta)
                .expect("token progress")
                .0,
            "llm"
        );

        let llm = StreamFrame::Raw(OutputSchema::new(
            "llm_output",
            0,
            json!({"content": "tok"}),
        ));
        assert!(progress_for_frame(DuplexProgressMode::Steps, &llm).is_none());
        assert_eq!(
            progress_for_frame(DuplexProgressMode::Tokens, &llm)
                .expect("llm_output progress")
                .0,
            "llm"
        );

        let done = StreamFrame::Chunk(
            crate::controller::schema::controller_output::ControllerOutputChunk::new(
                0,
                ControllerOutputPayload::task_completion(vec![DataFrame::text("ok")]),
            )
            .with_last_chunk(),
        );
        assert_eq!(
            progress_for_frame(DuplexProgressMode::Steps, &done)
                .expect("terminal progress")
                .0,
            "terminal"
        );
    }

    struct TwoChunkExecutor;

    #[async_trait]
    impl DuplexTaskExecutor for TwoChunkExecutor {
        async fn execute_ability(
            &self,
            _task_id: &str,
            _session: Arc<TaskScopedAgentSessionApi>,
        ) -> Result<Vec<crate::controller::schema::controller_output::ControllerOutputChunk>, String>
        {
            Ok(vec![
                crate::controller::schema::controller_output::ControllerOutputChunk::new(
                    0,
                    ControllerOutputPayload::processing(vec![DataFrame::text("working")]),
                ),
                crate::controller::schema::controller_output::ControllerOutputChunk::new(
                    1,
                    ControllerOutputPayload::task_completion(vec![DataFrame::text("done")]),
                )
                .with_last_chunk(),
            ])
        }
    }

    /// P3.3/P3.4: a worker invocation emits correlated AGENT_PROGRESS events
    /// and keeps token deltas out of `steps` mode.
    #[tokio::test]
    async fn worker_emits_correlated_progress_and_keeps_steps_token_free() {
        let sink = Arc::new(RecordingProgressSink::default());
        let worker = worker_with_executor(
            "worker-progress",
            Arc::new(TwoChunkExecutor),
            DuplexProgressMode::Steps,
            Arc::clone(&sink),
        )
        .await;
        let result = worker
            .invoke_shared(
                json!({"query": "go"}),
                worker_session("worker-sess", "wt-1", "turn-1"),
            )
            .await
            .expect("worker invoke");
        assert!(result.to_string().contains("done"), "{result}");

        let events = sink.events.lock().expect("events lock").clone();
        let terminal = events
            .iter()
            .find(|event| event["stage"] == "terminal")
            .expect("terminal progress event");
        assert_eq!(terminal["turnId"], "turn-1");
        assert_eq!(terminal["workerTaskId"], "wt-1");
        assert_eq!(terminal["parentToolCallId"], "call-1");
        assert_eq!(terminal["agentId"], "worker-progress");
        assert_eq!(terminal["sessionId"], "worker-sess");
        assert!(
            events.iter().all(|event| event["stage"] != "llm"),
            "steps mode must not emit token deltas: {events:?}"
        );
    }

    /// P3.2: progress off and steps return the same single P2P result.
    #[tokio::test]
    async fn worker_progress_off_and_steps_return_the_same_result() {
        let off = worker_with_executor(
            "worker-off",
            Arc::new(EchoExecutor {
                sessions: Arc::new(Mutex::new(Vec::new())),
                delay: Duration::ZERO,
            }),
            DuplexProgressMode::Off,
            Arc::new(RecordingProgressSink::default()),
        )
        .await;
        let steps = worker_with_executor(
            "worker-steps",
            Arc::new(EchoExecutor {
                sessions: Arc::new(Mutex::new(Vec::new())),
                delay: Duration::ZERO,
            }),
            DuplexProgressMode::Steps,
            Arc::new(RecordingProgressSink::default()),
        )
        .await;
        let off_result = off
            .invoke_shared(json!({"query": "q"}), Session::new(Some("s-off")))
            .await
            .expect("off invoke");
        let steps_result = steps
            .invoke_shared(json!({"query": "q"}), Session::new(Some("s-steps")))
            .await
            .expect("steps invoke");
        assert_eq!(off_result, steps_result);
        assert!(off_result.to_string().contains("echo-result"));
    }

    /// P3.4 end-to-end: `TeamRuntime::send_with_metadata` → envelope →
    /// router session state → duplex worker progress.
    #[tokio::test]
    async fn p2p_metadata_reaches_the_duplex_worker_progress() {
        use crate::multi_agent::team::BaseTeam;
        use crate::multi_agent::teams::{HierarchicalMsgbusTeam, HierarchicalTeamConfig};
        use crate::multi_agent::TeamCard;

        let _ = crate::runner::Runner::global();
        let suffix = &uuid::Uuid::new_v4().to_string()[..8];
        let worker_id = format!("duplex-worker-{suffix}");
        let inner = DuplexReActAgent::new(card(&worker_id), runtime_config(), None)
            .await
            .expect("worker builds");
        let seen = Arc::new(Mutex::new(Vec::new()));
        inner
            .controller()
            .add_task_executor(
                "react",
                Arc::new(EchoExecutor {
                    sessions: Arc::clone(&seen),
                    delay: Duration::ZERO,
                }),
            )
            .await;
        let recorder = Arc::new(RecordingProgressSink::default());
        let sink: Arc<dyn DuplexProgressSink> =
            Arc::clone(&recorder) as Arc<dyn DuplexProgressSink>;
        let factory: crate::single_agent::base::AgentFactory = {
            let inner = Arc::clone(&inner);
            let sink = Arc::clone(&sink);
            Arc::new(move || {
                Box::new(
                    DuplexTeamAgent::from_arc(Arc::clone(&inner), false)
                        .with_progress(DuplexProgressMode::Steps)
                        .with_progress_sink(Arc::clone(&sink)),
                )
            })
        };

        let team_card = TeamCard::new(
            &format!("duplex-p2p-team-{suffix}"),
            &format!("duplex-p2p-team-{suffix}"),
            "p3 p2p metadata",
        );
        let mut team = HierarchicalMsgbusTeam::new(
            team_card,
            HierarchicalTeamConfig::new(card(&format!("sup-{suffix}"))),
        );
        team.add_agent(card(&worker_id), factory)
            .await
            .expect("register worker");

        let mut metadata = HashMap::new();
        metadata.insert(
            team_metadata::WORKER_TASK_ID.to_string(),
            json!("wt-e2e"),
        );
        metadata.insert(team_metadata::TURN_ID.to_string(), json!("turn-e2e"));
        metadata.insert(
            team_metadata::PARENT_TOOL_CALL_ID.to_string(),
            json!("call-e2e"),
        );
        let result = team
            .runtime()
            .send_with_metadata(
                json!({"query": "hi"}),
                &worker_id,
                "supervisor",
                Some("sess-e2e"),
                Some(10.0),
                metadata,
            )
            .await
            .expect("P2P worker send");
        assert!(result.to_string().contains("echo-result"), "{result}");
        assert_eq!(
            seen.lock().expect("sessions lock").as_slice(),
            ["sess-e2e".to_string()]
        );

        let events = recorder.events.lock().expect("events lock").clone();
        let terminal = events
            .iter()
            .find(|event| event["stage"] == "terminal")
            .expect("terminal progress event");
        assert_eq!(terminal["workerTaskId"], "wt-e2e");
        assert_eq!(terminal["turnId"], "turn-e2e");
        assert_eq!(terminal["parentToolCallId"], "call-e2e");
        assert_eq!(terminal["agentId"], worker_id);
    }

    /// P3.5: a follow-up input reaches the running worker and runs a second
    /// task on the same session.
    #[tokio::test]
    async fn steer_worker_feeds_a_running_worker() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let started = Arc::new(tokio::sync::Semaphore::new(0));
        let release = Arc::new(tokio::sync::Semaphore::new(0));
        let worker = Arc::new(
            worker_with_executor(
                "worker-steer",
                Arc::new(GatedExecutor {
                    calls: Arc::clone(&calls),
                    started: Arc::clone(&started),
                    release: Arc::clone(&release),
                }),
                DuplexProgressMode::Steps,
                Arc::new(RecordingProgressSink::default()),
            )
            .await,
        );

        let first = {
            let worker = Arc::clone(&worker);
            tokio::spawn(async move {
                worker
                    .invoke_shared(
                        json!({"query": "first"}),
                        worker_session("steer-sess", "wt-steer", "turn-steer"),
                    )
                    .await
            })
        };
        let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
            .await
            .expect("first task started")
            .expect("started semaphore");
        permit.forget();

        assert!(
            list_duplex_workers()
                .iter()
                .any(|worker| worker.worker_task_id == "wt-steer"),
            "the running worker is registered for steer/cancel"
        );
        assert!(steer_worker("wt-steer", json!({"query": "more"}))
            .await
            .expect("steer accepted"));

        release.add_permits(1);
        let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
            .await
            .expect("steer task started")
            .expect("started semaphore");
        permit.forget();
        release.add_permits(1);

        tokio::time::timeout(Duration::from_secs(10), first)
            .await
            .expect("first invoke returned")
            .expect("join")
            .expect("first invoke");
        let seen = calls.lock().expect("calls lock").clone();
        assert_eq!(seen, vec!["steer-sess".to_string(), "steer-sess".to_string()]);
    }

    async fn gated_worker(
        id: &str,
    ) -> (
        Arc<DuplexTeamAgent>,
        Arc<tokio::sync::Semaphore>,
        Arc<tokio::sync::Semaphore>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let started = Arc::new(tokio::sync::Semaphore::new(0));
        let release = Arc::new(tokio::sync::Semaphore::new(0));
        let worker = Arc::new(
            worker_with_executor(
                id,
                Arc::new(GatedExecutor {
                    calls,
                    started: Arc::clone(&started),
                    release: Arc::clone(&release),
                }),
                DuplexProgressMode::Steps,
                Arc::new(RecordingProgressSink::default()),
            )
            .await,
        );
        (worker, started, release)
    }

    struct PendingTurnExecutor;

    #[async_trait]
    impl DuplexTurnExecutor for PendingTurnExecutor {
        async fn run_turn(&self, _context: DuplexTurnContext) -> Result<Value, BaseError> {
            futures::future::pending::<Result<Value, BaseError>>().await
        }

        async fn send_input(
            &self,
            _context: &DuplexTurnContext,
            _message: Value,
        ) -> Result<(), BaseError> {
            Ok(())
        }
    }

    /// P4.3: the P3 worker adapter records its `workerTaskId` on the turn
    /// registry entry named by the session's `team.turnId`.
    #[tokio::test]
    async fn worker_registration_notes_its_turn() {
        let turn_id = format!("turn-link-{}", &uuid::Uuid::new_v4().to_string()[..8]);
        let registry = DuplexTurnRegistry::global();
        registry
            .start_turn(
                Arc::new(PendingTurnExecutor),
                DuplexTurnStartRequest {
                    session_id: "conv-link".to_string(),
                    message: json!({"query": "go"}),
                    turn_id: Some(turn_id.clone()),
                    config: None,
                },
            )
            .expect("turn admitted");

        let worker = worker_with_executor(
            "worker-link",
            Arc::new(EchoExecutor {
                sessions: Arc::new(Mutex::new(Vec::new())),
                delay: Duration::ZERO,
            }),
            DuplexProgressMode::Off,
            Arc::new(RecordingProgressSink::default()),
        )
        .await;
        worker
            .invoke_shared(
                json!({"query": "work"}),
                worker_session("link-sess", "wt-link", &turn_id),
            )
            .await
            .expect("worker invoke");

        let snapshot = registry.turn_status(&turn_id).expect("turn snapshot");
        assert_eq!(snapshot.worker_task_ids, vec!["wt-link".to_string()]);
        registry.cancel_turn(&turn_id).await.expect("cleanup cancel");
    }

    /// P3.5: cancel targets one worker; the other worker completes normally.
    #[tokio::test]
    async fn cancel_worker_does_not_cross_talk() {
        let (first, first_started, _first_release) = gated_worker("worker-cancel-1").await;
        let (second, second_started, second_release) = gated_worker("worker-cancel-2").await;

        let first_run = {
            let worker = Arc::clone(&first);
            tokio::spawn(async move {
                worker
                    .invoke_shared(
                        json!({"query": "first"}),
                        worker_session("cancel-sess-1", "wt-cancel-1", "turn-c"),
                    )
                    .await
            })
        };
        let second_run = {
            let worker = Arc::clone(&second);
            tokio::spawn(async move {
                worker
                    .invoke_shared(
                        json!({"query": "second"}),
                        worker_session("cancel-sess-2", "wt-cancel-2", "turn-c"),
                    )
                    .await
            })
        };
        for semaphore in [&first_started, &second_started] {
            let permit = tokio::time::timeout(Duration::from_secs(5), semaphore.acquire())
                .await
                .expect("task started")
                .expect("started semaphore");
            permit.forget();
        }

        assert!(cancel_worker("wt-cancel-1").await.expect("cancel call"));
        let cancelled = tokio::time::timeout(Duration::from_secs(10), first_run)
            .await
            .expect("cancelled invoke returned")
            .expect("join")
            .expect_err("cancelled worker must fail");
        assert!(cancelled.message().contains("TEAM_CANCELLED"), "{cancelled}");

        second_release.add_permits(1);
        let second_result = tokio::time::timeout(Duration::from_secs(10), second_run)
            .await
            .expect("second invoke returned")
            .expect("join")
            .expect("second invoke");
        assert!(second_result.to_string().contains("done"), "{second_result}");

        let live = list_duplex_workers();
        assert!(
            live.iter().all(|worker| worker.worker_task_id != "wt-cancel-1"),
            "cancelled worker unregisters after its invoke returns: {live:?}"
        );
    }
}
