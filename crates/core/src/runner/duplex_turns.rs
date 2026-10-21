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

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::common::exception::{build_error, BaseError, StatusCode};

mod types;

use types::BridgeTurnEventSink;
pub use types::{
    forward_turn_event_to_team_events, DuplexOutputPolicy, DuplexTurnConfig, DuplexTurnContext,
    DuplexTurnEventSink, DuplexTurnExecutor, DuplexTurnSnapshot, DuplexTurnStartRequest,
    DuplexTurnStatus, DEFAULT_MAX_CONCURRENT_TURNS, DEFAULT_MAX_RETAINED_TURNS,
    DEFAULT_TURN_TTL_MS, TEAM_TURN_ID_KEY,
};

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
            return Err(turn_error("TURN_INVALID_REQUEST", "session_id is required"));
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
                        session.pending.insert(order, (turn_id.to_string(), output));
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
    pub async fn send_input(&self, turn_id: &str, message: Value) -> Result<(), BaseError> {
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
mod tests;
