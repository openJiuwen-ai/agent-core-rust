//! Duplex turn registry (P4).
//!
//! A team-level ledger for concurrent duplex turns. Unlike the react team
//! runtime (one in-flight turn per session, `TEAM_BUSY`), duplex mode allows
//! several turns per session; this registry owns their lifecycle:
//!
//! - `start_turn` admits a new turn (capacity / retained-record limits), gives
//!   it a `turnId` + per-turn agent session id (`session#turnId`), and spawns
//!   the executor;
//! - `send_input` appends an input to an existing turn (same turn);
//! - `cancel_turn` is first-writer-wins against completion;
//! - `turn_status` / `list_turns` expose snapshots;
//! - `TURN_STARTED` / `TURN_MERGED` / `TURN_COMPLETED` / `TURN_FAILED` /
//!   `TURN_CANCELLED` events carry the turn id and the per-turn output.
//!
//! Output policy is per session (P4.4):
//!
//! - `queue` (default): `TURN_MERGED`/`TURN_COMPLETED` are delivered in turn
//!   start order, so the voice host speaks one turn at a time;
//! - `drop`: a turn that completes while an older turn is still running has
//!   its output suppressed (`TURN_MERGED` with `payload.suppressed=true`);
//! - `interleave`: each turn's output is delivered as soon as it completes.
//!
//! The executor is a host port: the JNI/Java layer (P5) plugs in the real
//! team invocation; L1 tests inject a controllable stub. The worker adapter
//! (P3) calls [`DuplexTurnRegistry::note_worker_task`] when a worker starts so
//! snapshots and `TURN_MERGED` list the turn's workers.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::multi_agent_bridge::{self, TeamEvent, TeamEventPayload};

/// Reserved turn id key carried in the team message / session state
/// (`team.turnId`). Shared with P2P metadata.
pub const TEAM_TURN_ID_KEY: &str = "team.turnId";

/// Default per-session concurrent turn limit (`duplex.maxConcurrentTurns`).
pub const DEFAULT_MAX_CONCURRENT_TURNS: usize = 4;
/// Default retention for terminal, delivered turn records (10 minutes).
pub const DEFAULT_TURN_TTL_MS: i64 = 600_000;
/// Default upper bound on retained turn records.
pub const DEFAULT_MAX_RETAINED_TURNS: usize = 1_024;

/// Lifecycle of one duplex turn (mirrors `p0-interface-draft.md` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplexTurnStatus {
    Accepted,
    Running,
    InputRequired,
    Completed,
    Failed,
    Cancelled,
}

impl DuplexTurnStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "ACCEPTED",
            Self::Running => "RUNNING",
            Self::InputRequired => "INPUT_REQUIRED",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
            Self::Cancelled => "CANCELLED",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// How concurrent turn outputs are delivered to the host (P4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DuplexOutputPolicy {
    /// Deliver merged outputs in turn start order (voice default).
    #[default]
    Queue,
    /// Suppress a turn's output while an older turn is still running.
    Drop,
    /// Deliver each turn's output as soon as it completes.
    Interleave,
}

impl DuplexOutputPolicy {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "queue" => Some(Self::Queue),
            "drop" => Some(Self::Drop),
            "interleave" => Some(Self::Interleave),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Drop => "drop",
            Self::Interleave => "interleave",
        }
    }
}

/// Registry limits for one turn (team-level `duplex` config maps here in P5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuplexTurnConfig {
    /// Concurrent non-terminal turns allowed per session (0 = unlimited).
    pub max_concurrent_turns: usize,
    pub output_policy: DuplexOutputPolicy,
    /// Terminal, delivered records are pruned after this many ms (0 = never).
    pub ttl_ms: i64,
    /// Upper bound on retained turn records (0 = unlimited).
    pub max_retained_turns: usize,
}

impl Default for DuplexTurnConfig {
    fn default() -> Self {
        Self {
            max_concurrent_turns: DEFAULT_MAX_CONCURRENT_TURNS,
            output_policy: DuplexOutputPolicy::Queue,
            ttl_ms: DEFAULT_TURN_TTL_MS,
            max_retained_turns: DEFAULT_MAX_RETAINED_TURNS,
        }
    }
}

impl DuplexTurnConfig {
    pub fn new(max_concurrent_turns: usize, output_policy: DuplexOutputPolicy) -> Self {
        Self {
            max_concurrent_turns,
            output_policy,
            ..Self::default()
        }
    }
}

/// Admit one turn.
#[derive(Debug, Clone)]
pub struct DuplexTurnStartRequest {
    /// Conversation/session id shared by the turns of one dialogue.
    pub session_id: String,
    pub message: Value,
    /// Optional caller-selected id; generated as `turn_{n}` when absent.
    pub turn_id: Option<String>,
    /// Per-turn override; falls back to the registry default.
    pub config: Option<DuplexTurnConfig>,
}

impl DuplexTurnStartRequest {
    pub fn new(session_id: impl Into<String>, message: Value) -> Self {
        Self {
            session_id: session_id.into(),
            message,
            turn_id: None,
            config: None,
        }
    }
}

/// Execution context handed to the host executor.
#[derive(Debug, Clone)]
pub struct DuplexTurnContext {
    pub turn_id: String,
    /// Logical conversation/session id (shared across turns).
    pub session_id: String,
    /// Per-turn agent session id (`session#turnId`); old workers stay isolated.
    pub turn_session_id: String,
    pub message: Value,
}

/// Host port that actually runs a turn (JNI/Java in P5; stubs in L1 tests).
#[async_trait]
pub trait DuplexTurnExecutor: Send + Sync {
    /// Run one turn to completion. The returned value is the merged output
    /// delivered in `TURN_MERGED`.
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError>;

    /// Append an input to an existing turn (steer / same-turn input).
    async fn send_input(
        &self,
        context: &DuplexTurnContext,
        message: Value,
    ) -> Result<(), BaseError>;

    /// Best-effort cancellation hook (e.g. cancel the turn's workers).
    async fn cancel_turn(&self, _context: &DuplexTurnContext) {}
}

/// Sink for `TURN_*` events. The default forwards to the team callback
/// framework; tests inject a recorder.
#[async_trait]
pub trait DuplexTurnEventSink: Send + Sync {
    async fn emit(&self, event: Value);
}

struct BridgeTurnEventSink;

#[async_trait]
impl DuplexTurnEventSink for BridgeTurnEventSink {
    async fn emit(&self, event: Value) {
        forward_turn_event_to_team_events(&event).await;
    }
}

/// Forward one `TURN_*` JSON event to the process team callback framework.
///
/// Public so the JNI sink can install its own Java dispatch while keeping the
/// `TeamEvents` path alive.
pub async fn forward_turn_event_to_team_events(event: &Value) {
    let Some(events) = multi_agent_bridge::events() else {
        return;
    };
    let Some(kind) = event.get("type").and_then(Value::as_str) else {
        return;
    };
    let team_event = match kind {
        "TURN_STARTED" => TeamEvent::TurnStarted,
        "TURN_MERGED" => TeamEvent::TurnMerged,
        "TURN_COMPLETED" => TeamEvent::TurnCompleted,
        "TURN_FAILED" => TeamEvent::TurnFailed,
        "TURN_CANCELLED" => TeamEvent::TurnCancelled,
        _ => return,
    };
    let mut payload = TeamEventPayload::new();
    if let Value::Object(map) = event {
        for (key, value) in map {
            payload.insert(key.clone(), value.clone());
        }
    }
    events.emit(team_event, payload).await;
}

/// Snapshot exposed to hosts (`nativeTurnStatus` / `nativeListTurns`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplexTurnSnapshot {
    pub turn_id: String,
    pub session_id: String,
    pub turn_session_id: String,
    pub status: String,
    pub worker_task_ids: Vec<String>,
    pub output: Option<Value>,
    pub error: Option<Value>,
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
}

struct TurnRecord {
    turn_id: String,
    session_id: String,
    turn_session_id: String,
    context: DuplexTurnContext,
    executor: Arc<dyn DuplexTurnExecutor>,
    status: DuplexTurnStatus,
    output: Option<Value>,
    error: Option<Value>,
    worker_task_ids: Vec<String>,
    started_at_ms: i64,
    updated_at_ms: i64,
    /// Per-session start order (output policy ordering).
    order: u64,
    /// True once the terminal events were emitted (Queue may defer them).
    delivered: bool,
    cancel: CancellationToken,
    config: DuplexTurnConfig,
}

impl TurnRecord {
    fn snapshot(&self) -> DuplexTurnSnapshot {
        DuplexTurnSnapshot {
            turn_id: self.turn_id.clone(),
            session_id: self.session_id.clone(),
            turn_session_id: self.turn_session_id.clone(),
            status: self.status.as_str().to_string(),
            worker_task_ids: self.worker_task_ids.clone(),
            output: self.output.clone(),
            error: self.error.clone(),
            started_at_ms: self.started_at_ms,
            updated_at_ms: self.updated_at_ms,
        }
    }
}

/// Per-session output ordering state.
struct SessionTurnState {
    /// Next order whose output/terminal event may be emitted.
    next_order: u64,
    /// Next order assigned to a new turn.
    last_order: u64,
    /// Completed outputs waiting for earlier turns (order -> (turnId, output)).
    pending: BTreeMap<u64, (String, Value)>,
    /// Terminal turns without output (failed/cancelled), so they do not block.
    no_output: BTreeSet<u64>,
    policy: DuplexOutputPolicy,
}

struct TurnState {
    turns: HashMap<String, TurnRecord>,
    sessions: HashMap<String, SessionTurnState>,
}

/// Process-level duplex turn registry. Hosts may create their own (tests) or
/// use [`DuplexTurnRegistry::global`] (JNI/Java facade).
pub struct DuplexTurnRegistry {
    state: Mutex<TurnState>,
    event_sink: RwLock<Option<Arc<dyn DuplexTurnEventSink>>>,
    config: DuplexTurnConfig,
    next_turn_id: AtomicU64,
}

static GLOBAL_REGISTRY: OnceLock<Arc<DuplexTurnRegistry>> = OnceLock::new();

impl DuplexTurnRegistry {
    pub fn new(config: DuplexTurnConfig) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(TurnState {
                turns: HashMap::new(),
                sessions: HashMap::new(),
            }),
            event_sink: RwLock::new(Some(Arc::new(BridgeTurnEventSink))),
            config,
            next_turn_id: AtomicU64::new(0),
        })
    }

    /// Process-global registry used by the JNI/Java facade and by the P3
    /// worker adapter's `note_worker_task` hook.
    pub fn global() -> Arc<Self> {
        Arc::clone(
            GLOBAL_REGISTRY.get_or_init(|| DuplexTurnRegistry::new(DuplexTurnConfig::default())),
        )
    }

    pub fn set_event_sink(&self, sink: Option<Arc<dyn DuplexTurnEventSink>>) {
        let mut guard = self
            .event_sink
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = sink;
    }

    fn lock(&self) -> MutexGuard<'_, TurnState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    async fn emit(&self, event: Value) {
        let sink = self
            .event_sink
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(sink) = sink {
            sink.emit(event).await;
        }
    }

    /// Admit a turn and spawn its executor. Must be called inside a tokio
    /// runtime (the run task is spawned).
    pub fn start_turn(
        self: &Arc<Self>,
        executor: Arc<dyn DuplexTurnExecutor>,
        request: DuplexTurnStartRequest,
    ) -> Result<DuplexTurnSnapshot, BaseError> {
        if request.session_id.trim().is_empty() {
            return Err(turn_error(
                "TURN_INVALID_REQUEST",
                "session_id is required",
            ));
        }
        let config = request.config.unwrap_or(self.config);
        let turn_id = request
            .turn_id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| {
                format!(
                    "turn_{}",
                    self.next_turn_id.fetch_add(1, Ordering::SeqCst) + 1
                )
            });
        let now = now_ms();
        let turn_session_id = format!("{}#{turn_id}", request.session_id);
        let mut state = self.lock();
        sweep_locked(&mut state, now);

        if state.turns.contains_key(&turn_id) {
            return Err(turn_error(
                "TURN_ALREADY_EXISTS",
                format!("turn '{turn_id}' already exists"),
            ));
        }
        if config.max_concurrent_turns > 0 {
            let active = state
                .turns
                .values()
                .filter(|record| {
                    record.session_id == request.session_id && !record.status.is_terminal()
                })
                .count();
            if active >= config.max_concurrent_turns {
                return Err(turn_error(
                    "TURN_CAPACITY_EXCEEDED",
                    format!(
                        "session '{}' already has {active} active turn(s) (max {})",
                        request.session_id, config.max_concurrent_turns
                    ),
                ));
            }
        }
        if !trim_retained(&mut state, config.max_retained_turns) {
            return Err(turn_error(
                "TURN_CAPACITY_EXCEEDED",
                format!(
                    "turn registry is full ({} retained)",
                    config.max_retained_turns
                ),
            ));
        }

        let session = state
            .sessions
            .entry(request.session_id.clone())
            .or_insert_with(|| SessionTurnState {
                next_order: 0,
                last_order: 0,
                pending: BTreeMap::new(),
                no_output: BTreeSet::new(),
                policy: config.output_policy,
            });
        session.policy = config.output_policy;
        let order = session.last_order;
        session.last_order += 1;

        let context = DuplexTurnContext {
            turn_id: turn_id.clone(),
            session_id: request.session_id.clone(),
            turn_session_id: turn_session_id.clone(),
            message: request.message,
        };
        let record = TurnRecord {
            turn_id: turn_id.clone(),
            session_id: request.session_id.clone(),
            turn_session_id,
            context,
            executor,
            status: DuplexTurnStatus::Accepted,
            output: None,
            error: None,
            worker_task_ids: Vec::new(),
            started_at_ms: now,
            updated_at_ms: now,
            order,
            delivered: false,
            cancel: CancellationToken::new(),
            config,
        };
        let snapshot = record.snapshot();
        state.turns.insert(turn_id.clone(), record);
        drop(state);

        let registry = Arc::clone(self);
        let spawn_turn_id = turn_id;
        tokio::spawn(async move {
            registry.run_turn(&spawn_turn_id).await;
        });
        Ok(snapshot)
    }

    /// Run one admitted turn. Spawned by [`Self::start_turn`].
    async fn run_turn(&self, turn_id: &str) {
        let started = {
            let mut state = self.lock();
            let Some(record) = state.turns.get_mut(turn_id) else {
                return;
            };
            if record.status != DuplexTurnStatus::Accepted {
                return;
            }
            record.status = DuplexTurnStatus::Running;
            record.updated_at_ms = now_ms();
            (
                Arc::clone(&record.executor),
                record.context.clone(),
                record.cancel.clone(),
                record.session_id.clone(),
            )
        };
        let (executor, context, cancel, session_id) = started;
        self.emit(base_event("TURN_STARTED", turn_id, &session_id, json!({})))
            .await;

        // When cancel wins, the canceller already recorded CANCELLED and
        // emitted the event; dropping the run future also drops the executor
        // work (the host may additionally use `cancel_turn`).
        let outcome = tokio::select! {
            result = executor.run_turn(context) => Some(result),
            _ = cancel.cancelled() => None,
        };
        match outcome {
            Some(Ok(output)) => self.complete_turn(turn_id, output).await,
            Some(Err(error)) => self.fail_turn(turn_id, error).await,
            None => {}
        }
    }

    async fn complete_turn(&self, turn_id: &str, output: Value) {
        let events = {
            let mut state = self.lock();
            let now = now_ms();
            let (session_id, order) = {
                let Some(record) = state.turns.get_mut(turn_id) else {
                    return;
                };
                if record.status != DuplexTurnStatus::Running {
                    return;
                }
                record.status = DuplexTurnStatus::Completed;
                record.output = Some(output.clone());
                record.updated_at_ms = now;
                (record.session_id.clone(), record.order)
            };

            let mut events = Vec::new();
            let TurnState { turns, sessions } = &mut *state;
            let policy = sessions
                .get(&session_id)
                .map(|session| session.policy)
                .unwrap_or(DuplexOutputPolicy::Queue);
            match policy {
                DuplexOutputPolicy::Queue => {
                    if let Some(session) = sessions.get_mut(&session_id) {
                        session
                            .pending
                            .insert(order, (turn_id.to_string(), output));
                        drain_queue(turns, session, &mut events);
                    }
                }
                DuplexOutputPolicy::Interleave => {
                    mark_delivered(turns, turn_id, now);
                    if let Some(record) = turns.get(turn_id) {
                        events.push(merged_event(record, None, false));
                        events.push(completed_event(record));
                    }
                    if let Some(session) = sessions.get_mut(&session_id) {
                        if session.next_order <= order {
                            session.next_order = order + 1;
                        }
                    }
                }
                DuplexOutputPolicy::Drop => {
                    let busy = turns.values().any(|record| {
                        record.session_id == session_id
                            && record.order < order
                            && !record.status.is_terminal()
                    });
                    mark_delivered(turns, turn_id, now);
                    if let Some(record) = turns.get(turn_id) {
                        events.push(merged_event(record, Some(&output), busy));
                        events.push(completed_event(record));
                    }
                    if let Some(session) = sessions.get_mut(&session_id) {
                        if session.next_order <= order {
                            session.next_order = order + 1;
                        }
                        session.pending.clear();
                    }
                }
            }
            events
        };
        for event in events {
            self.emit(event).await;
        }
    }

    async fn fail_turn(&self, turn_id: &str, error: BaseError) {
        let events = {
            let mut state = self.lock();
            let now = now_ms();
            let (session_id, order) = {
                let Some(record) = state.turns.get_mut(turn_id) else {
                    return;
                };
                if record.status != DuplexTurnStatus::Running {
                    return;
                }
                record.status = DuplexTurnStatus::Failed;
                record.error = Some(error.to_dict());
                record.updated_at_ms = now;
                record.delivered = true;
                (record.session_id.clone(), record.order)
            };
            let mut events = Vec::new();
            if let Some(record) = state.turns.get(turn_id) {
                events.push(failed_event(record));
            }
            terminate_in_queue(&mut state, &session_id, order, &mut events);
            events
        };
        for event in events {
            self.emit(event).await;
        }
    }

    /// Append an input to a live turn. Missing/terminal turns are errors.
    pub async fn send_input(
        &self,
        turn_id: &str,
        message: Value,
    ) -> Result<(), BaseError> {
        let (executor, context) = {
            let mut state = self.lock();
            let Some(record) = state.turns.get_mut(turn_id) else {
                return Err(turn_error(
                    "TURN_NOT_FOUND",
                    format!("turn '{turn_id}' does not exist"),
                ));
            };
            if record.status.is_terminal() {
                return Err(turn_error(
                    "TURN_ALREADY_TERMINAL",
                    format!("turn '{turn_id}' is {}", record.status.as_str()),
                ));
            }
            record.updated_at_ms = now_ms();
            (Arc::clone(&record.executor), record.context.clone())
        };
        executor.send_input(&context, message).await
    }

    /// Cancel a turn (first-writer-wins). Returns `false` for unknown or
    /// already-terminal turns.
    pub async fn cancel_turn(&self, turn_id: &str) -> Result<bool, BaseError> {
        let cancel_data = {
            let mut state = self.lock();
            let now = now_ms();
            let Some(record) = state.turns.get_mut(turn_id) else {
                return Ok(false);
            };
            if record.status.is_terminal() {
                return Ok(false);
            }
            record.status = DuplexTurnStatus::Cancelled;
            record.updated_at_ms = now;
            record.delivered = true;
            record.cancel.cancel();
            (
                Arc::clone(&record.executor),
                record.context.clone(),
                record.session_id.clone(),
                record.order,
            )
        };
        let (executor, context, session_id, order) = cancel_data;
        executor.cancel_turn(&context).await;

        let events = {
            let mut state = self.lock();
            let mut events = Vec::new();
            if let Some(record) = state.turns.get(turn_id) {
                events.push(cancelled_event(record, "explicit"));
            }
            terminate_in_queue(&mut state, &session_id, order, &mut events);
            events
        };
        for event in events {
            self.emit(event).await;
        }
        Ok(true)
    }

    /// Snapshot of one turn (sweeps expired records first).
    pub fn turn_status(&self, turn_id: &str) -> Option<DuplexTurnSnapshot> {
        let mut state = self.lock();
        sweep_locked(&mut state, now_ms());
        state.turns.get(turn_id).map(TurnRecord::snapshot)
    }

    /// Snapshots for one session (or all sessions), ordered by start time.
    pub fn list_turns(&self, session_id: Option<&str>) -> Vec<DuplexTurnSnapshot> {
        let mut state = self.lock();
        sweep_locked(&mut state, now_ms());
        let mut turns: Vec<&TurnRecord> = state
            .turns
            .values()
            .filter(|record| session_id.map(|id| record.session_id == id).unwrap_or(true))
            .collect();
        turns.sort_by_key(|record| (record.started_at_ms, record.order));
        turns.into_iter().map(TurnRecord::snapshot).collect()
    }

    /// Record a P3 worker under its turn (called by the worker adapter).
    pub fn note_worker_task(&self, turn_id: &str, worker_task_id: &str) {
        if worker_task_id.trim().is_empty() {
            return;
        }
        let mut state = self.lock();
        if let Some(record) = state.turns.get_mut(turn_id) {
            if !record.status.is_terminal()
                && !record
                    .worker_task_ids
                    .iter()
                    .any(|existing| existing == worker_task_id)
            {
                record.worker_task_ids.push(worker_task_id.to_string());
            }
        }
    }

    /// Drop terminal, delivered records past their TTL. Returns the number of
    /// removed records (P5 `nativeTurnSweep`).
    pub fn sweep(&self) -> usize {
        let mut state = self.lock();
        sweep_locked(&mut state, now_ms())
    }
}

fn mark_delivered(turns: &mut HashMap<String, TurnRecord>, turn_id: &str, now: i64) {
    if let Some(record) = turns.get_mut(turn_id) {
        record.delivered = true;
        record.updated_at_ms = now;
    }
}

/// Emit queued completions in turn order. Completed turns wait here until all
/// earlier turns are terminal (failed/cancelled turns are in `no_output`).
fn drain_queue(
    turns: &mut HashMap<String, TurnRecord>,
    session: &mut SessionTurnState,
    events: &mut Vec<Value>,
) {
    loop {
        let order = session.next_order;
        if let Some((turn_id, output)) = session.pending.remove(&order) {
            session.next_order += 1;
            mark_delivered(turns, &turn_id, now_ms());
            if let Some(record) = turns.get(&turn_id) {
                events.push(merged_event(record, Some(&output), false));
                events.push(completed_event(record));
            }
            continue;
        }
        if session.no_output.remove(&order) {
            session.next_order += 1;
            continue;
        }
        break;
    }
}

/// Advance the output queue for a failed/cancelled turn (no output).
fn terminate_in_queue(
    state: &mut TurnState,
    session_id: &str,
    order: u64,
    events: &mut Vec<Value>,
) {
    let TurnState { turns, sessions } = state;
    let Some(session) = sessions.get_mut(session_id) else {
        return;
    };
    match session.policy {
        DuplexOutputPolicy::Queue => {
            session.no_output.insert(order);
            drain_queue(turns, session, events);
        }
        DuplexOutputPolicy::Drop => {
            if session.next_order <= order {
                session.next_order = order + 1;
            }
            session.pending.clear();
        }
        DuplexOutputPolicy::Interleave => {}
    }
}

fn trim_retained(state: &mut TurnState, max_retained: usize) -> bool {
    if max_retained == 0 {
        return true;
    }
    while state.turns.len() >= max_retained {
        let oldest = state
            .turns
            .values()
            .filter(|record| record.status.is_terminal() && record.delivered)
            .min_by_key(|record| (record.updated_at_ms, record.order))
            .map(|record| record.turn_id.clone());
        match oldest {
            Some(turn_id) => {
                state.turns.remove(&turn_id);
            }
            None => return false,
        }
    }
    true
}

fn sweep_locked(state: &mut TurnState, now: i64) -> usize {
    let expired: Vec<String> = state
        .turns
        .values()
        .filter(|record| {
            record.status.is_terminal()
                && record.delivered
                && record.config.ttl_ms > 0
                && now.saturating_sub(record.updated_at_ms) >= record.config.ttl_ms
        })
        .map(|record| record.turn_id.clone())
        .collect();
    if expired.is_empty() {
        return 0;
    }
    let removed = expired.len();
    for turn_id in expired {
        state.turns.remove(&turn_id);
    }
    let live_sessions: HashSet<String> = state
        .turns
        .values()
        .map(|record| record.session_id.clone())
        .collect();
    state
        .sessions
        .retain(|session_id, _| live_sessions.contains(session_id));
    removed
}

fn base_event(type_: &str, turn_id: &str, session_id: &str, payload: Value) -> Value {
    json!({
        "apiVersion": 1,
        "type": type_,
        "turnId": turn_id,
        "sessionId": session_id,
        "payload": payload,
        "tsMs": now_ms(),
    })
}

fn merged_event(record: &TurnRecord, output: Option<&Value>, suppressed: bool) -> Value {
    let payload = if suppressed {
        json!({
            "suppressed": true,
            "reason": "output_policy=drop",
            "workers": record.worker_task_ids,
        })
    } else {
        json!({
            "suppressed": false,
            "output": output.cloned().unwrap_or(Value::Null),
            "workers": record.worker_task_ids,
        })
    };
    base_event("TURN_MERGED", &record.turn_id, &record.session_id, payload)
}

fn completed_event(record: &TurnRecord) -> Value {
    base_event(
        "TURN_COMPLETED",
        &record.turn_id,
        &record.session_id,
        json!({"status": record.status.as_str()}),
    )
}

fn failed_event(record: &TurnRecord) -> Value {
    base_event(
        "TURN_FAILED",
        &record.turn_id,
        &record.session_id,
        json!({"error": record.error.clone().unwrap_or(Value::Null)}),
    )
}

fn cancelled_event(record: &TurnRecord, reason: &str) -> Value {
    base_event(
        "TURN_CANCELLED",
        &record.turn_id,
        &record.session_id,
        json!({"reason": reason}),
    )
}

fn turn_error(code: &str, message: impl Into<String>) -> BaseError {
    build_error(StatusCode::Error, format!("{code}: {}", message.into()))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    use tokio::sync::Semaphore;

    struct RecordingSink {
        events: Mutex<Vec<Value>>,
    }

    impl RecordingSink {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                events: Mutex::new(Vec::new()),
            })
        }

        fn events(&self) -> Vec<Value> {
            self.events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }

        fn types_for(&self, turn_id: &str) -> Vec<String> {
            self.events()
                .iter()
                .filter(|event| event["turnId"] == turn_id)
                .filter_map(|event| event["type"].as_str().map(str::to_string))
                .collect()
        }

        fn merged_for(&self, turn_id: &str) -> Option<Value> {
            self.events()
                .into_iter()
                .find(|event| event["turnId"] == turn_id && event["type"] == "TURN_MERGED")
        }
    }

    #[async_trait]
    impl DuplexTurnEventSink for RecordingSink {
        async fn emit(&self, event: Value) {
            self.events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(event);
        }
    }

    /// Counts events without retaining them; used by the soak so the observer
    /// does not dominate the RSS sample.
    struct CountingSink {
        count: AtomicUsize,
    }

    impl CountingSink {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                count: AtomicUsize::new(0),
            })
        }

        fn count(&self) -> usize {
            self.count.load(Ordering::Relaxed)
        }
    }

    #[async_trait]
    impl DuplexTurnEventSink for CountingSink {
        async fn emit(&self, _event: Value) {
            self.count.fetch_add(1, Ordering::Relaxed);
        }
    }

    async fn wait_event_count(sink: &CountingSink, at_least: usize) {
        for _ in 0..10_000 {
            if sink.count() >= at_least {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("expected {at_least} events, got {}", sink.count());
    }

    struct EchoExecutor;

    #[async_trait]
    impl DuplexTurnExecutor for EchoExecutor {
        async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
            Ok(json!({"echo": context.turn_id, "session": context.turn_session_id}))
        }

        async fn send_input(
            &self,
            _context: &DuplexTurnContext,
            _message: Value,
        ) -> Result<(), BaseError> {
            Ok(())
        }
    }

    struct GatedExecutor {
        started: Mutex<HashMap<String, Arc<Semaphore>>>,
        release: Mutex<HashMap<String, Arc<Semaphore>>>,
        inputs: Mutex<Vec<(String, Value)>>,
        cancels: Mutex<Vec<String>>,
        failures: Mutex<HashSet<String>>,
    }

    impl GatedExecutor {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                started: Mutex::new(HashMap::new()),
                release: Mutex::new(HashMap::new()),
                inputs: Mutex::new(Vec::new()),
                cancels: Mutex::new(Vec::new()),
                failures: Mutex::new(HashSet::new()),
            })
        }

        fn gate(&self, turn_id: &str) -> (Arc<Semaphore>, Arc<Semaphore>) {
            let mut started = self
                .started
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let started = Arc::clone(
                started
                    .entry(turn_id.to_string())
                    .or_insert_with(|| Arc::new(Semaphore::new(0))),
            );
            let mut release = self
                .release
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let release = Arc::clone(
                release
                    .entry(turn_id.to_string())
                    .or_insert_with(|| Arc::new(Semaphore::new(0))),
            );
            (started, release)
        }

        fn release(&self, turn_id: &str) {
            self.gate(turn_id).1.add_permits(1);
        }

        fn fail(&self, turn_id: &str) {
            self.failures
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(turn_id.to_string());
        }
    }

    #[async_trait]
    impl DuplexTurnExecutor for GatedExecutor {
        async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
            let (started, release) = self.gate(&context.turn_id);
            started.add_permits(1);
            let permit = release
                .acquire()
                .await
                .map_err(|error| build_error(StatusCode::Error, error.to_string()))?;
            permit.forget();
            if self
                .failures
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .contains(&context.turn_id)
            {
                return Err(build_error(
                    StatusCode::Error,
                    format!("boom-{}", context.turn_id),
                ));
            }
            Ok(json!({"echo": context.turn_id}))
        }

        async fn send_input(
            &self,
            context: &DuplexTurnContext,
            message: Value,
        ) -> Result<(), BaseError> {
            self.inputs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((context.turn_id.clone(), message));
            Ok(())
        }

        async fn cancel_turn(&self, context: &DuplexTurnContext) {
            self.cancels
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(context.turn_id.clone());
        }
    }

    fn registry_with_sink(
        config: DuplexTurnConfig,
    ) -> (Arc<DuplexTurnRegistry>, Arc<RecordingSink>) {
        let registry = DuplexTurnRegistry::new(config);
        let sink = RecordingSink::new();
        registry.set_event_sink(Some(sink.clone()));
        (registry, sink)
    }

    async fn wait_status(
        registry: &DuplexTurnRegistry,
        turn_id: &str,
        want: DuplexTurnStatus,
    ) {
        for _ in 0..1_000 {
            if registry
                .turn_status(turn_id)
                .map(|snapshot| snapshot.status == want.as_str())
                .unwrap_or(false)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!(
            "turn {turn_id} did not reach {}: {:?}",
            want.as_str(),
            registry.turn_status(turn_id)
        );
    }

    async fn wait_started(executor: &GatedExecutor, turn_id: &str) {
        let (started, _) = executor.gate(turn_id);
        let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
            .await
            .expect("turn started in time")
            .expect("started semaphore");
        permit.forget();
    }

    async fn wait_event(sink: &RecordingSink, type_: &str, turn_id: &str) {
        for _ in 0..1_000 {
            if sink
                .events()
                .iter()
                .any(|event| event["type"] == type_ && event["turnId"] == turn_id)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("event {type_} for {turn_id} not emitted");
    }

    #[tokio::test]
    async fn start_turn_runs_and_emits_started_merged_completed() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
        let snapshot = registry
            .start_turn(
                Arc::new(EchoExecutor),
                DuplexTurnStartRequest::new("conv-1", json!({"query": "hi"})),
            )
            .expect("start turn");
        let turn_id = snapshot.turn_id.clone();
        assert_eq!(snapshot.status, DuplexTurnStatus::Accepted.as_str());
        assert!(snapshot.turn_session_id.starts_with("conv-1#turn_"));

        wait_status(&registry, &turn_id, DuplexTurnStatus::Completed).await;
        wait_event(&sink, "TURN_COMPLETED", &turn_id).await;

        assert_eq!(
            sink.types_for(&turn_id),
            vec!["TURN_STARTED", "TURN_MERGED", "TURN_COMPLETED"]
        );
        let merged = sink.merged_for(&turn_id).expect("merged event");
        assert_eq!(merged["payload"]["output"]["echo"], turn_id);
        assert_eq!(merged["payload"]["suppressed"], false);

        let snapshot = registry.turn_status(&turn_id).expect("snapshot");
        assert_eq!(snapshot.status, DuplexTurnStatus::Completed.as_str());
        assert_eq!(snapshot.output.expect("output")["echo"], turn_id);
    }

    /// P4.2/P4.3/P4.4: two turns run concurrently; a later completion waits
    /// for the earlier turn in `queue` mode; neither turn cancels the other.
    #[tokio::test]
    async fn concurrent_turns_keep_their_outputs_and_queue_order() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
        let executor = GatedExecutor::new();
        let first = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-2", json!({"query": "a"})),
            )
            .expect("first turn");
        wait_started(&executor, &first.turn_id).await;
        let second = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-2", json!({"query": "b"})),
            )
            .expect("second turn");
        wait_started(&executor, &second.turn_id).await;

        assert_eq!(registry.list_turns(Some("conv-2")).len(), 2);
        executor.release(&second.turn_id);
        wait_status(&registry, &second.turn_id, DuplexTurnStatus::Completed).await;
        // Queue: the later turn completed, but its events wait for turn 1.
        assert!(sink.merged_for(&second.turn_id).is_none());
        assert_eq!(
            registry
                .turn_status(&first.turn_id)
                .expect("first snapshot")
                .status,
            DuplexTurnStatus::Running.as_str(),
            "a new input must not cancel the older turn"
        );

        executor.release(&first.turn_id);
        wait_event(&sink, "TURN_COMPLETED", &first.turn_id).await;
        wait_event(&sink, "TURN_COMPLETED", &second.turn_id).await;
        let merged: Vec<String> = sink
            .events()
            .iter()
            .filter(|event| event["type"] == "TURN_MERGED")
            .map(|event| event["turnId"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(merged, vec![first.turn_id.clone(), second.turn_id.clone()]);
        assert_eq!(sink.merged_for(&first.turn_id).expect("first merged")["payload"]["output"]
            ["echo"], first.turn_id);
        assert_eq!(sink.merged_for(&second.turn_id).expect("second merged")["payload"]["output"]
            ["echo"], second.turn_id);
    }

    #[tokio::test]
    async fn capacity_is_per_session() {
        let (registry, _sink) = registry_with_sink(DuplexTurnConfig::new(
            1,
            DuplexOutputPolicy::Queue,
        ));
        let executor = GatedExecutor::new();
        let first = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-cap-1", json!({"query": "a"})),
            )
            .expect("first turn");
        wait_started(&executor, &first.turn_id).await;

        let error = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-cap-1", json!({"query": "b"})),
            )
            .expect_err("same session over capacity");
        assert!(error.message().contains("TURN_CAPACITY_EXCEEDED"), "{error}");

        let other = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-cap-2", json!({"query": "c"})),
            )
            .expect("other session has its own capacity");
        wait_started(&executor, &other.turn_id).await;

        executor.release(&first.turn_id);
        executor.release(&other.turn_id);
        wait_status(&registry, &first.turn_id, DuplexTurnStatus::Completed).await;
        wait_status(&registry, &other.turn_id, DuplexTurnStatus::Completed).await;
    }

    #[tokio::test]
    async fn send_input_targets_the_selected_turn() {
        let (registry, _sink) = registry_with_sink(DuplexTurnConfig::default());
        let executor = GatedExecutor::new();
        let turn = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-input", json!({"query": "a"})),
            )
            .expect("turn");
        wait_started(&executor, &turn.turn_id).await;

        registry
            .send_input(&turn.turn_id, json!({"query": "more"}))
            .await
            .expect("input accepted");
        assert_eq!(
            executor
                .inputs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .as_slice(),
            [(turn.turn_id.clone(), json!({"query": "more"}))]
        );
        assert_eq!(registry.list_turns(Some("conv-input")).len(), 1);

        assert!(registry
            .send_input("missing", json!({"query": "x"}))
            .await
            .expect_err("missing turn")
            .message()
            .contains("TURN_NOT_FOUND"));

        registry.cancel_turn(&turn.turn_id).await.expect("cancel");
        wait_status(&registry, &turn.turn_id, DuplexTurnStatus::Cancelled).await;
        assert!(registry
            .send_input(&turn.turn_id, json!({"query": "late"}))
            .await
            .expect_err("terminal turn")
            .message()
            .contains("TURN_ALREADY_TERMINAL"));
    }

    #[tokio::test]
    async fn cancel_is_first_wins_and_targets_one_turn() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
        let executor = GatedExecutor::new();
        let first = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-cancel", json!({"query": "a"})),
            )
            .expect("first");
        wait_started(&executor, &first.turn_id).await;
        let second = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-cancel", json!({"query": "b"})),
            )
            .expect("second");
        wait_started(&executor, &second.turn_id).await;

        assert!(registry.cancel_turn(&first.turn_id).await.expect("cancel"));
        wait_event(&sink, "TURN_CANCELLED", &first.turn_id).await;
        assert_eq!(
            executor
                .cancels
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .as_slice(),
            [first.turn_id.clone()]
        );
        assert!(!registry.cancel_turn(&first.turn_id).await.expect("second cancel is false"));
        assert_eq!(
            registry
                .turn_status(&second.turn_id)
                .expect("second snapshot")
                .status,
            DuplexTurnStatus::Running.as_str(),
            "cancelling one turn must not touch its sibling"
        );

        executor.release(&second.turn_id);
        wait_event(&sink, "TURN_COMPLETED", &second.turn_id).await;
        assert_eq!(
            sink.types_for(&first.turn_id),
            vec!["TURN_STARTED", "TURN_CANCELLED"]
        );
        assert!(sink.merged_for(&first.turn_id).is_none());
    }

    /// A failed turn emits `TURN_FAILED` and does not block later outputs.
    #[tokio::test]
    async fn failed_turn_emits_failed_and_releases_the_queue() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
        let executor = GatedExecutor::new();
        let failing = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-fail", json!({"query": "bad"})),
            )
            .expect("failing turn");
        wait_started(&executor, &failing.turn_id).await;
        let later = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-fail", json!({"query": "good"})),
            )
            .expect("later turn");
        wait_started(&executor, &later.turn_id).await;

        executor.release(&later.turn_id);
        wait_status(&registry, &later.turn_id, DuplexTurnStatus::Completed).await;
        // Queue: the later completion waits for the failing turn's terminal.
        assert!(sink.merged_for(&later.turn_id).is_none());

        executor.fail(&failing.turn_id);
        executor.release(&failing.turn_id);
        wait_event(&sink, "TURN_FAILED", &failing.turn_id).await;
        wait_event(&sink, "TURN_COMPLETED", &later.turn_id).await;

        assert_eq!(
            sink.types_for(&failing.turn_id),
            vec!["TURN_STARTED", "TURN_FAILED"]
        );
        assert_eq!(
            registry
                .turn_status(&failing.turn_id)
                .expect("failed snapshot")
                .status,
            DuplexTurnStatus::Failed.as_str()
        );
        assert!(registry
            .turn_status(&failing.turn_id)
            .expect("failed snapshot")
            .error
            .is_some());
    }

    #[tokio::test]
    async fn drop_policy_suppresses_output_while_an_older_turn_runs() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(
            4,
            DuplexOutputPolicy::Drop,
        ));
        let executor = GatedExecutor::new();
        let older = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-drop", json!({"query": "a"})),
            )
            .expect("older");
        wait_started(&executor, &older.turn_id).await;
        let newer = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-drop", json!({"query": "b"})),
            )
            .expect("newer");
        wait_started(&executor, &newer.turn_id).await;

        executor.release(&newer.turn_id);
        wait_event(&sink, "TURN_COMPLETED", &newer.turn_id).await;
        let suppressed = sink.merged_for(&newer.turn_id).expect("newer merged");
        assert_eq!(suppressed["payload"]["suppressed"], true);

        executor.release(&older.turn_id);
        wait_event(&sink, "TURN_COMPLETED", &older.turn_id).await;
        let delivered = sink.merged_for(&older.turn_id).expect("older merged");
        assert_eq!(delivered["payload"]["suppressed"], false);
        assert_eq!(delivered["payload"]["output"]["echo"], older.turn_id);
    }

    #[tokio::test]
    async fn interleave_policy_delivers_as_completed() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(
            4,
            DuplexOutputPolicy::Interleave,
        ));
        let executor = GatedExecutor::new();
        let older = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-interleave", json!({"query": "a"})),
            )
            .expect("older");
        wait_started(&executor, &older.turn_id).await;
        let newer = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-interleave", json!({"query": "b"})),
            )
            .expect("newer");
        wait_started(&executor, &newer.turn_id).await;

        executor.release(&newer.turn_id);
        wait_event(&sink, "TURN_COMPLETED", &newer.turn_id).await;
        executor.release(&older.turn_id);
        wait_event(&sink, "TURN_COMPLETED", &older.turn_id).await;

        let completed: Vec<String> = sink
            .events()
            .iter()
            .filter(|event| event["type"] == "TURN_COMPLETED")
            .map(|event| event["turnId"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(completed, vec![newer.turn_id.clone(), older.turn_id.clone()]);
    }

    #[tokio::test]
    async fn worker_task_ids_are_attached_to_their_turn() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
        let executor = GatedExecutor::new();
        let first = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-workers", json!({"query": "a"})),
            )
            .expect("first");
        wait_started(&executor, &first.turn_id).await;
        let second = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-workers", json!({"query": "b"})),
            )
            .expect("second");
        wait_started(&executor, &second.turn_id).await;

        registry.note_worker_task(&first.turn_id, "w-1");
        registry.note_worker_task(&first.turn_id, "w-2");
        registry.note_worker_task(&second.turn_id, "w-3");
        assert_eq!(
            registry
                .turn_status(&first.turn_id)
                .expect("first snapshot")
                .worker_task_ids,
            vec!["w-1", "w-2"]
        );

        executor.release(&first.turn_id);
        executor.release(&second.turn_id);
        wait_event(&sink, "TURN_COMPLETED", &first.turn_id).await;
        wait_event(&sink, "TURN_COMPLETED", &second.turn_id).await;
        assert_eq!(
            sink.merged_for(&first.turn_id).expect("first merged")["payload"]["workers"],
            json!(["w-1", "w-2"])
        );
        assert_eq!(
            sink.merged_for(&second.turn_id).expect("second merged")["payload"]["workers"],
            json!(["w-3"])
        );
    }

    #[tokio::test]
    async fn ttl_prunes_delivered_terminal_turns() {
        let mut config = DuplexTurnConfig::default();
        config.ttl_ms = 20;
        let (registry, sink) = registry_with_sink(config);
        let turn = registry
            .start_turn(
                Arc::new(EchoExecutor),
                DuplexTurnStartRequest::new("conv-ttl", json!({"query": "a"})),
            )
            .expect("turn");
        wait_event(&sink, "TURN_COMPLETED", &turn.turn_id).await;
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(
            registry.list_turns(Some("conv-ttl")).is_empty(),
            "terminal delivered turns are pruned after the TTL"
        );
    }

    /// P4.6 L5-style: ten concurrent turns complete, one merged event each, in
    /// start order, with the per-turn output intact.
    #[tokio::test]
    async fn ten_concurrent_turns_complete_with_one_merged_each() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(
            10,
            DuplexOutputPolicy::Queue,
        ));
        let executor = GatedExecutor::new();
        let mut turns = Vec::new();
        for index in 0..10 {
            let turn = registry
                .start_turn(
                    Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                    DuplexTurnStartRequest::new(
                        "conv-l5",
                        json!({"query": format!("q{index}")}),
                    ),
                )
                .expect("start turn");
            wait_started(&executor, &turn.turn_id).await;
            turns.push(turn);
        }

        for turn in turns.iter().rev() {
            executor.release(&turn.turn_id);
        }
        for turn in &turns {
            wait_event(&sink, "TURN_COMPLETED", &turn.turn_id).await;
        }

        let merged: Vec<Value> = sink
            .events()
            .into_iter()
            .filter(|event| event["type"] == "TURN_MERGED")
            .collect();
        assert_eq!(merged.len(), turns.len(), "exactly one merged per turn");
        let merged_ids: Vec<String> = merged
            .iter()
            .map(|event| event["turnId"].as_str().unwrap_or_default().to_string())
            .collect();
        let expected: Vec<String> = turns.iter().map(|turn| turn.turn_id.clone()).collect();
        assert_eq!(merged_ids, expected);
        for (event, turn) in merged.iter().zip(turns.iter()) {
            assert_eq!(event["payload"]["output"]["echo"], turn.turn_id);
            assert_eq!(event["payload"]["suppressed"], false);
        }
    }

    /// P6.2: ten concurrent turns with two workers each; worker ids stay on
    /// their turn and every turn gets exactly one merged event.
    #[tokio::test]
    async fn ten_turns_with_two_workers_keep_their_worker_ids() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(
            10,
            DuplexOutputPolicy::Queue,
        ));
        let executor = GatedExecutor::new();
        let mut turns = Vec::new();
        for index in 0..10 {
            let turn = registry
                .start_turn(
                    Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                    DuplexTurnStartRequest::new(
                        "conv-p6-workers",
                        json!({"query": format!("q{index}")}),
                    ),
                )
                .expect("start turn");
            wait_started(&executor, &turn.turn_id).await;
            registry.note_worker_task(&turn.turn_id, &format!("w{index}-1"));
            registry.note_worker_task(&turn.turn_id, &format!("w{index}-2"));
            turns.push(turn);
        }

        for turn in turns.iter().rev() {
            executor.release(&turn.turn_id);
        }
        for turn in &turns {
            wait_event(&sink, "TURN_COMPLETED", &turn.turn_id).await;
        }

        for (index, turn) in turns.iter().enumerate() {
            assert_eq!(
                sink.types_for(&turn.turn_id),
                vec!["TURN_STARTED", "TURN_MERGED", "TURN_COMPLETED"]
            );
            assert_eq!(
                sink.merged_for(&turn.turn_id).expect("merged")["payload"]["workers"],
                json!([format!("w{index}-1"), format!("w{index}-2")])
            );
        }
    }

    /// P6.2: cancel racing natural completion yields exactly one terminal
    /// state, and a cancelled turn never emits `TURN_MERGED`.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancel_and_completion_race_keeps_one_terminal_state() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(
            0,
            DuplexOutputPolicy::Interleave,
        ));
        let executor = GatedExecutor::new();
        for index in 0..50 {
            let turn = registry
                .start_turn(
                    Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                    DuplexTurnStartRequest::new(
                        format!("conv-p6-race-{index}"),
                        json!({"query": index}),
                    ),
                )
                .expect("start turn");
            wait_started(&executor, &turn.turn_id).await;

            let cancel_registry = Arc::clone(&registry);
            let cancel_turn = turn.turn_id.clone();
            let cancel_task = tokio::spawn(async move {
                cancel_registry.cancel_turn(&cancel_turn).await
            });
            let release_executor = Arc::clone(&executor);
            let release_turn = turn.turn_id.clone();
            let release_task = tokio::spawn(async move {
                release_executor.release(&release_turn);
            });
            let (cancel_result, release_result) = tokio::join!(cancel_task, release_task);
            release_result.expect("release task");
            let cancel_won = cancel_result
                .expect("cancel task")
                .expect("cancel call");

            let mut types = sink.types_for(&turn.turn_id);
            for _ in 0..200 {
                if types
                    .iter()
                    .any(|type_| type_ == "TURN_COMPLETED" || type_ == "TURN_CANCELLED")
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
                types = sink.types_for(&turn.turn_id);
            }
            let completed = types.iter().any(|type_| type_ == "TURN_COMPLETED");
            let cancelled = types.iter().any(|type_| type_ == "TURN_CANCELLED");
            assert!(
                completed ^ cancelled,
                "turn {} must terminate exactly once: {types:?}",
                turn.turn_id
            );
            assert_eq!(
                sink.merged_for(&turn.turn_id).is_some(),
                completed,
                "merged only for completed turns: {types:?}"
            );
            if cancel_won {
                assert!(cancelled, "cancel won but no TURN_CANCELLED: {types:?}");
            } else {
                assert!(completed, "cancel lost but no TURN_COMPLETED: {types:?}");
            }
            let status = registry
                .turn_status(&turn.turn_id)
                .expect("snapshot after the race")
                .status;
            assert_eq!(
                status,
                if completed {
                    DuplexTurnStatus::Completed.as_str()
                } else {
                    DuplexTurnStatus::Cancelled.as_str()
                }
            );
        }
    }

    /// P6.2: forty concurrent turns with two workers each (event storm); the
    /// queue policy still delivers exactly one merged event per turn, in start
    /// order.
    #[tokio::test]
    async fn event_storm_keeps_one_merged_per_turn_in_order() {
        let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(
            40,
            DuplexOutputPolicy::Queue,
        ));
        let executor = GatedExecutor::new();
        let mut turns = Vec::new();
        for index in 0..40 {
            let turn = registry
                .start_turn(
                    Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                    DuplexTurnStartRequest::new(
                        "conv-p6-storm",
                        json!({"query": format!("q{index}")}),
                    ),
                )
                .expect("start turn");
            wait_started(&executor, &turn.turn_id).await;
            registry.note_worker_task(&turn.turn_id, &format!("w{index}-1"));
            registry.note_worker_task(&turn.turn_id, &format!("w{index}-2"));
            turns.push(turn);
        }

        for turn in turns.iter().rev() {
            executor.release(&turn.turn_id);
        }
        for turn in &turns {
            wait_event(&sink, "TURN_COMPLETED", &turn.turn_id).await;
        }

        let events = sink.events();
        assert_eq!(events.len(), turns.len() * 3, "started + merged + completed");
        let merged_ids: Vec<String> = events
            .iter()
            .filter(|event| event["type"] == "TURN_MERGED")
            .map(|event| event["turnId"].as_str().unwrap_or_default().to_string())
            .collect();
        let expected: Vec<String> = turns.iter().map(|turn| turn.turn_id.clone()).collect();
        assert_eq!(merged_ids, expected, "queue order is start order");
        for (index, turn) in turns.iter().enumerate() {
            assert_eq!(
                sink.merged_for(&turn.turn_id).expect("merged")["payload"]["workers"],
                json!([format!("w{index}-1"), format!("w{index}-2")])
            );
        }
    }

    /// P6.3 soak entry (ignored by default). Runs `DUPLEX_SOAK_TURNS` (default
    /// 2000) completed turns through the real registry and samples
    /// `/proc/self/status`.
    ///
    /// ```text
    /// cargo test -p openjiuwen-core --lib duplex_soak_keeps_threads_and_rss_bounded \
    ///     -- --ignored --nocapture
    /// ```
    #[tokio::test]
    #[ignore = "soak: run explicitly with --ignored"]
    async fn duplex_soak_keeps_threads_and_rss_bounded() {
        let turns: usize = std::env::var("DUPLEX_SOAK_TURNS")
            .ok()
            .and_then(|value| value.parse().ok())
            .filter(|value| *value > 0)
            .unwrap_or(2_000);
        let mut config = DuplexTurnConfig::new(0, DuplexOutputPolicy::Interleave);
        config.ttl_ms = 1;
        let registry = DuplexTurnRegistry::new(config);
        let sink = CountingSink::new();
        registry.set_event_sink(Some(sink.clone()));

        for index in 0..10 {
            registry
                .start_turn(
                    Arc::new(EchoExecutor) as Arc<dyn DuplexTurnExecutor>,
                    DuplexTurnStartRequest::new("soak-warmup", json!({"i": index})),
                )
                .expect("warmup turn");
        }
        wait_event_count(&sink, 30).await;
        registry.sweep();

        let Some((rss_before, threads_before)) = proc_status() else {
            println!("[duplex-soak] /proc/self/status unavailable; sampling skipped");
            return;
        };
        let started = Instant::now();
        let mut expected_events = sink.count();
        for index in 0..turns {
            registry
                .start_turn(
                    Arc::new(EchoExecutor) as Arc<dyn DuplexTurnExecutor>,
                    DuplexTurnStartRequest::new("soak", json!({"i": index})),
                )
                .expect("soak turn");
            expected_events += 3;
            wait_event_count(&sink, expected_events).await;
            if index % 200 == 0 {
                registry.sweep();
            }
        }
        registry.sweep();
        tokio::time::sleep(Duration::from_millis(50)).await;

        let (rss_after, threads_after) =
            proc_status().expect("/proc/self/status after the soak");
        println!(
            "[duplex-soak] turns={turns} elapsedMs={} rssBefore={rss_before}KB \
             rssAfter={rss_after}KB threadsBefore={threads_before} \
             threadsAfter={threads_after}",
            started.elapsed().as_millis()
        );
        assert!(
            threads_after <= threads_before + 2,
            "thread growth: {threads_before} -> {threads_after}"
        );
        assert!(
            rss_after <= rss_before + 256 * 1024,
            "RSS growth: {rss_before}KB -> {rss_after}KB"
        );
    }

    /// `(VmRSS kB, Threads)` from `/proc/self/status`; `None` off Linux.
    fn proc_status() -> Option<(u64, u64)> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let mut rss_kb = None;
        let mut threads = None;
        for line in status.lines() {
            if let Some(value) = line.strip_prefix("VmRSS:") {
                rss_kb = value.split_whitespace().next()?.parse().ok();
            } else if let Some(value) = line.strip_prefix("Threads:") {
                threads = value.split_whitespace().next()?.parse().ok();
            }
        }
        Some((rss_kb?, threads?))
    }
}
