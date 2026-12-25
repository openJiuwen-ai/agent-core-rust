//! Duplex turn registry (single-foreground model).
//!
//! A session has at most one **foreground** turn. A new foreground turn
//! supersedes the current one: the old turn is marked `SUPERSEDED`, its
//! executor is asked to force-finish (silent barge), and the new turn starts
//! only after the old one reaches a terminal state or the boundary wait
//! expires. Background completion rounds (`U*`) are tracked separately and
//! never take the foreground slot.
//!
//! The registry owns lifecycle/state; the host executor owns the actual
//! ReactLoop and worker dispatch. All state transitions are guarded by a
//! single `Mutex`; no await is performed while holding it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::react::late_tool_result_merge_rail::{
    LateResultMode, LateToolResult, LateToolResultStore,
};
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;

mod types;

use types::BridgeTurnEventSink;
pub use types::{
    forward_turn_event_to_team_events, DuplexLateResultPolicy, DuplexTurnConfig, DuplexTurnContext,
    DuplexTurnEventSink, DuplexTurnExecutor, DuplexTurnSnapshot, DuplexTurnStartRequest,
    DuplexTurnStatus, LateDelivery, LateWorkerResult, SupersedeAck, SupersedeMode,
    SupersedeRequest, TurnCancelReason, TurnKind, DEFAULT_LATE_MERGE_GRACE_MS,
    DEFAULT_MAX_RETAINED_TURNS, DEFAULT_TURN_TTL_MS, DEFAULT_UA_BOUNDARY_WAIT_MS,
    TEAM_AGENT_SESSION_ID_KEY, TEAM_TURN_ID_KEY,
};

/// local-async 完成结果路由到 turn runtime 后的处理结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LateAsyncRoute {
    /// 不是 turn runtime 能处理的结果（未知 turn / 同一 turn / 无后继）：
    /// 保持既有的 `U*` 后台完成行为。
    NotRouted,
    /// 已排队到运行中后继 turn 的合并 rail。
    MergeQueued,
    /// 所属 turn 已被显式取消（或策略为 `drop`）：丢弃该迟到结果。
    Suppressed,
}

pub(crate) use crate::duplexagent::react::merge_window::{
    merge_window_clear_session, merge_window_close, merge_window_record_supersede,
};

/// Readable text from a tool result payload.
#[cfg(test)]
pub(crate) fn readable_tool_output(output: &str) -> String {
    let trimmed = output.trim();
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
        if map.get("ok").and_then(Value::as_bool) == Some(false) {
            if let Some(error) = map.get("error").and_then(Value::as_str) {
                return error.to_string();
            }
        }
        if let (Some(action), Some(value)) =
            (map.get("action").and_then(Value::as_str), map.get("value"))
        {
            let value = value
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| value.to_string());
            return format!("{action}={value}");
        }
        for key in ["output", "content", "result", "state"] {
            if let Some(value) = map.get(key) {
                return match value {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
            }
        }
    }
    trimmed.to_string()
}

/// Mark a barging user message with the SA-compatible `[INTERRUPT]` prefix.
/// Idempotent: an already-marked query is left unchanged.
fn mark_interrupt_message(message: &mut Value) {
    let Some(query) = message
        .get("query")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return;
    };
    if query.trim_start().starts_with("[INTERRUPT]") {
        return;
    }
    if let Some(object) = message.as_object_mut() {
        object.insert(
            "query".to_string(),
            Value::String(format!("[INTERRUPT]{query}")),
        );
    }
}

struct TurnRecord {
    turn_id: String,
    session_id: String,
    turn_session_id: String,
    context: DuplexTurnContext,
    executor: Arc<dyn DuplexTurnExecutor>,
    status: DuplexTurnStatus,
    kind: TurnKind,
    output: Option<Value>,
    error: Option<Value>,
    worker_task_ids: Vec<String>,
    host_task_ids: Vec<String>,
    superseded_by: Option<String>,
    /// 这个 turn 接管的前台 turn id（它 supersede 了谁）。
    supersedes: Option<String>,
    supersede_mode: Option<SupersedeMode>,
    started_at_ms: i64,
    updated_at_ms: i64,
    /// True once the terminal event was emitted.
    delivered: bool,
    cancel: CancellationToken,
    done_tx: watch::Sender<bool>,
    /// Ensures only one supersede driver is spawned per old turn.
    supersede_driver_started: bool,
    config: Arc<DuplexTurnConfig>,
}

impl TurnRecord {
    fn snapshot(&self) -> DuplexTurnSnapshot {
        DuplexTurnSnapshot {
            turn_id: self.turn_id.clone(),
            session_id: self.session_id.clone(),
            turn_session_id: self.turn_session_id.clone(),
            status: self.status.as_str().to_string(),
            kind: self.kind.as_str().to_string(),
            superseded_by: self.superseded_by.clone(),
            host_task_ids: self.host_task_ids.clone(),
            worker_task_ids: self.worker_task_ids.clone(),
            output: self.output.clone(),
            error: self.error.clone(),
            started_at_ms: self.started_at_ms,
            updated_at_ms: self.updated_at_ms,
        }
    }

    fn mark_done(&self) {
        let _ = self.done_tx.send(true);
    }
}

/// Foreground arbitration state for one session.
#[derive(Default)]
struct SessionForeground {
    /// Turn id currently owning the foreground slot (Running or Accepted).
    current: Option<String>,
    /// Latest foreground turn waiting for `current` to retire.
    queued: Option<String>,
}

struct TurnState {
    turns: HashMap<String, TurnRecord>,
    sessions: HashMap<String, SessionForeground>,
    /// Late worker results already turned into a U* round, keyed by session
    /// then call id. Guards against a result parked twice producing two
    /// background rounds.
    late_published: HashMap<String, HashSet<String>>,
}

/// Process-level duplex turn registry. Hosts may create their own (tests) or
/// use [`DuplexTurnRegistry::global`] (JNI/Java facade).
pub struct DuplexTurnRegistry {
    state: Mutex<TurnState>,
    event_sink: RwLock<Option<Arc<dyn DuplexTurnEventSink>>>,
    config: DuplexTurnConfig,
    next_turn_id: AtomicU64,
    restore_on_reject: bool,
}

static GLOBAL_REGISTRY: OnceLock<Arc<DuplexTurnRegistry>> = OnceLock::new();

impl DuplexTurnRegistry {
    pub fn new(config: DuplexTurnConfig) -> Arc<Self> {
        Self::create(config, false)
    }

    /// 语音识别可将打断判定为噪声。保留被接管轮次的结果，等待首段推理确认。
    pub(crate) fn for_voice(config: DuplexTurnConfig) -> Arc<Self> {
        Self::create(config, true)
    }

    fn create(config: DuplexTurnConfig, restore_on_reject: bool) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(TurnState {
                turns: HashMap::new(),
                sessions: HashMap::new(),
                late_published: HashMap::new(),
            }),
            event_sink: RwLock::new(Some(Arc::new(BridgeTurnEventSink))),
            config,
            next_turn_id: AtomicU64::new(0),
            restore_on_reject,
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

    /// Admit a turn. Foreground turns supersede the current foreground and
    /// start only after it retires; background completion turns never take the
    /// foreground slot.
    pub fn start_turn(
        self: &Arc<Self>,
        executor: Arc<dyn DuplexTurnExecutor>,
        mut request: DuplexTurnStartRequest,
    ) -> Result<DuplexTurnSnapshot, BaseError> {
        if request.session_id.trim().is_empty() {
            return Err(turn_error("TURN_INVALID_REQUEST", "session_id is required"));
        }
        let config = request
            .config
            .clone()
            .unwrap_or_else(|| Arc::new(self.config.clone()));
        let turn_id = request
            .turn_id
            .clone()
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| {
                format!(
                    "turn_{}",
                    self.next_turn_id.fetch_add(1, Ordering::SeqCst) + 1
                )
            });
        let now = now_ms();
        let turn_session_id = if request.kind == TurnKind::Foreground {
            // Team session stays per-turn for lifecycle isolation. The
            // supervisor's agent session is the base session (see the JNI
            // executor's `team.agentSessionId` metadata).
            format!("{}#{turn_id}", request.session_id)
        } else {
            format!("background-{turn_id}")
        };
        let mut state = self.lock();
        sweep_locked(&mut state, now);

        if state.turns.contains_key(&turn_id) {
            return Err(turn_error(
                "TURN_ALREADY_EXISTS",
                format!("turn '{turn_id}' already exists"),
            ));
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

        // A new foreground turn that interrupts a live/queued turn is marked
        // in the user message. The system prompt's interrupt rules then tell
        // the model the previous turn was interrupted and that its late tool
        // results must be reported together with the new request.
        let barge = request.kind == TurnKind::Foreground && {
            let current_live = state
                .sessions
                .get(&request.session_id)
                .and_then(|session| session.current.as_deref())
                .and_then(|current| state.turns.get(current))
                .map(|turn| {
                    matches!(
                        turn.status,
                        DuplexTurnStatus::Running
                            | DuplexTurnStatus::Accepted
                            | DuplexTurnStatus::Superseding
                    )
                })
                .unwrap_or(false);
            let queued = state
                .sessions
                .get(&request.session_id)
                .and_then(|session| session.queued.as_deref())
                .is_some();
            current_live || queued
        };
        if barge {
            mark_interrupt_message(&mut request.message);
        }

        let context = DuplexTurnContext {
            turn_id: turn_id.clone(),
            session_id: request.session_id.clone(),
            turn_session_id: turn_session_id.clone(),
            kind: request.kind,
            host_task_ids: Vec::new(),
            merge_window_ms: config.merge_window_ms,
            message: request.message,
        };
        let (done_tx, _done_rx) = watch::channel(false);
        let record = TurnRecord {
            turn_id: turn_id.clone(),
            session_id: request.session_id.clone(),
            turn_session_id,
            context,
            executor,
            status: DuplexTurnStatus::Accepted,
            kind: request.kind,
            output: None,
            error: None,
            worker_task_ids: Vec::new(),
            host_task_ids: Vec::new(),
            superseded_by: None,
            supersedes: None,
            supersede_mode: None,
            started_at_ms: now,
            updated_at_ms: now,
            delivered: false,
            cancel: CancellationToken::new(),
            done_tx,
            supersede_driver_started: false,
            config,
        };
        let snapshot = record.snapshot();
        state.turns.insert(turn_id.clone(), record);

        let mut start_now: Option<String> = None;
        let mut supersede_now: Option<String> = None;
        let mut deferred_events: Vec<Value> = Vec::new();

        if request.kind == TurnKind::BackgroundCompletion {
            // 前台或另一后台轮仍活跃时保留 Accepted，结束事件负责再次调度。
            if !session_busy_for_background(&state, &request.session_id, &turn_id) {
                start_now = Some(turn_id.clone());
            }
        } else {
            let current = state
                .sessions
                .get(&request.session_id)
                .and_then(|session| session.current.clone());
            match current {
                None => {
                    let session = state
                        .sessions
                        .entry(request.session_id.clone())
                        .or_default();
                    session.current = Some(turn_id.clone());
                    start_now = Some(turn_id.clone());
                }
                Some(old_id) if old_id == turn_id => {
                    // Duplicate guard already handled above.
                }
                Some(old_id) => {
                    // A newer foreground turn replaces any queued predecessor.
                    let queued = state
                        .sessions
                        .get_mut(&request.session_id)
                        .and_then(|session| session.queued.take());
                    if let Some(queued) = queued {
                        if queued != turn_id {
                            if let Some(old_queued) = state.turns.get_mut(&queued) {
                                if !old_queued.status.is_terminal() {
                                    old_queued.status = DuplexTurnStatus::Superseded;
                                    old_queued.superseded_by = Some(turn_id.clone());
                                    old_queued.supersede_mode = Some(SupersedeMode::NotStarted);
                                    old_queued.delivered = true;
                                    old_queued.updated_at_ms = now;
                                    old_queued.mark_done();
                                    deferred_events.push(superseded_event(
                                        old_queued,
                                        SupersedeMode::NotStarted,
                                    ));
                                }
                            }
                        }
                    }

                    let old_status = state.turns.get(&old_id).map(|record| record.status);
                    match old_status {
                        Some(DuplexTurnStatus::Running) | Some(DuplexTurnStatus::Accepted) => {
                            if let Some(new_record) = state.turns.get_mut(&turn_id) {
                                new_record.supersedes = Some(old_id.clone());
                            }
                            let old = state
                                .turns
                                .get_mut(&old_id)
                                .expect("foreground turn record must exist");
                            old.status = DuplexTurnStatus::Superseding;
                            old.superseded_by = Some(turn_id.clone());
                            old.updated_at_ms = now;
                            if !old.supersede_driver_started {
                                old.supersede_driver_started = true;
                                supersede_now = Some(old_id.clone());
                            }
                            let session = state
                                .sessions
                                .entry(request.session_id.clone())
                                .or_default();
                            session.queued = Some(turn_id.clone());
                        }
                        Some(status) if status.is_terminal() => {
                            // The slot was stale; the new turn can run immediately.
                            let session = state
                                .sessions
                                .entry(request.session_id.clone())
                                .or_default();
                            session.current = Some(turn_id.clone());
                            session.queued = None;
                            start_now = Some(turn_id.clone());
                        }
                        _ => {
                            let session = state
                                .sessions
                                .entry(request.session_id.clone())
                                .or_default();
                            session.queued = Some(turn_id.clone());
                        }
                    }
                }
            }
        }
        drop(state);

        for event in deferred_events {
            // No await-free emitter exists; spawn best-effort emission. The
            // registry's event consumers are ordered by the Java listener.
            let registry = Arc::clone(self);
            tokio::spawn(async move { registry.emit(event).await });
        }
        if let Some(old_id) = supersede_now {
            let registry = Arc::clone(self);
            let new_id = turn_id.clone();
            tokio::spawn(async move {
                registry.drive_supersede(old_id, new_id).await;
            });
        } else if let Some(next_id) = start_now {
            let registry = Arc::clone(self);
            tokio::spawn(async move {
                registry.run_turn(&next_id).await;
            });
        }
        Ok(snapshot)
    }

    /// Drive the old foreground turn to a terminal state, then start the latest
    /// queued foreground turn. Spawned by [`Self::start_turn`].
    async fn drive_supersede(self: Arc<Self>, old_id: String, new_id: String) {
        let (
            old_executor,
            old_context,
            mut done_rx,
            session_id,
            wait_ms,
            request,
        ) = {
            let state = self.lock();
            let Some(old) = state.turns.get(&old_id) else {
                return;
            };
            let request = SupersedeRequest {
                superseded_by: new_id.clone(),
                source_turn_id: old_id.clone(),
                host_task_ids: old.host_task_ids.clone(),
                late_result_policy: old.config.late_result_policy,
                late_merge_grace_ms: old.config.late_merge_grace_ms,
                interrupt_on_supersede: old.config.interrupt_on_supersede.clone(),
            };
            (
                Arc::clone(&old.executor),
                old.context.clone(),
                old.done_tx.subscribe(),
                old.session_id.clone(),
                old.config.ua_boundary_wait_ms,
                request,
            )
        };

        // 先建立窗口归属，即使首个 A 尚未到达，后续计划也能补登记。
        if matches!(
            request.late_result_policy,
            DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge
        ) {
            merge_window_record_supersede(&session_id, &new_id, [], []);
            if let Some(next) = self.lock().turns.get(&new_id) {
                crate::duplexagent::react::merge_window::set_timeout(
                    &session_id,
                    next.config.merge_window_ms,
                );
            }
        }

        // 1. Ask the host to mark the old React hosts superseded and commit
        //    in-flight placeholders (real T or synthetic T/A).
        let ack = match old_executor.supersede_turn(&old_context, request).await {
            Ok(ack) => ack,
            Err(error) => {
                log::warn!(
                    "[duplex-turn] supersede hook failed for {}: {}",
                    old_id,
                    error.message()
                );
                SupersedeAck::default()
            }
        };
        {
            let mut state = self.lock();
            if let Some(old) = state.turns.get_mut(&old_id) {
                for host in ack.host_task_ids {
                    if !old.host_task_ids.contains(&host) {
                        old.host_task_ids.push(host);
                    }
                }
                old.updated_at_ms = now_ms();
            }
        }

        // 2. Do not block the successor on the old turn's completion. With UA
        //    atomicity enabled, the successor's routing handler already waits
        //    for the old turn's first A (`SessionUaGate::await_prior_first_a`)
        //    before it starts inference, which is the only boundary it needs.
        // 3. Safety net: if the old loop ignores the supersede signal, hard
        //    cancel it in the background after the configured boundary wait.
        //    This no longer delays the successor.
        if wait_ms > 0 {
            let registry = Arc::clone(&self);
            let executor = Arc::clone(&old_executor);
            let context = old_context.clone();
            let old_id_bg = old_id.clone();
            tokio::spawn(async move {
                let retired = tokio::time::timeout(
                    std::time::Duration::from_millis(wait_ms.max(1)),
                    wait_for_done(&mut done_rx),
                )
                .await
                .is_ok();
                if retired {
                    return;
                }
                let should_cancel = {
                    let state = registry.lock();
                    state
                        .turns
                        .get(&old_id_bg)
                        .map(|old| {
                            old.status == DuplexTurnStatus::Superseding
                                // voice 需要老 turn 跑完以便 reject 时补播，不能
                                // 提前 hard cancel 丢掉 output。
                                && !registry.restore_on_reject
                        })
                        .unwrap_or(false)
                };
                if !should_cancel {
                    return;
                }
                executor
                    .cancel_turn(&context, TurnCancelReason::Superseded)
                    .await;
                let event = {
                    let mut state = registry.lock();
                    if let Some(old) = state.turns.get_mut(&old_id_bg) {
                        if old.status == DuplexTurnStatus::Superseding {
                            old.status = DuplexTurnStatus::Superseded;
                            old.supersede_mode = Some(SupersedeMode::HardCancel);
                            old.delivered = true;
                            old.updated_at_ms = now_ms();
                            old.mark_done();
                            Some(superseded_event(old, SupersedeMode::HardCancel))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some(event) = event {
                    registry.emit(event).await;
                }
                registry.schedule_waiting_background(&old_id_bg);
            });
        }

        // 4. Start the latest queued turn (a third query may have replaced it).
        let next = {
            let mut state = self.lock();
            let Some(session) = state.sessions.get_mut(&session_id) else {
                return;
            };
            if session.current.as_deref() != Some(&old_id) {
                return;
            }
            let next = session.queued.take();
            session.current = next.clone();
            next
        };
        if let Some(next) = next {
            self.run_turn(&next).await;
        }
    }

    /// Whether the executor that owns `turn_id` supports turn-runtime
    /// background completions for late staging results.
    pub(crate) fn supports_staging_background(&self, turn_id: &str) -> bool {
        self.lock()
            .turns
            .get(turn_id)
            .map(|record| record.executor.supports_staging_background())
            .unwrap_or(false)
    }

    /// Turn that owns `host_task_id` in `session_id`.
    ///
    /// `drive_supersede` records the old host task ids on the turn record
    /// before the placeholder scan, so a tool result that returns after the
    /// successor already finished can still find its source turn and be
    /// published as a turn-runtime background completion.
    pub(crate) fn turn_for_host_task(
        &self,
        session_id: &str,
        host_task_id: &str,
    ) -> Option<String> {
        if session_id.trim().is_empty() || host_task_id.trim().is_empty() {
            return None;
        }
        let state = self.lock();
        state
            .turns
            .values()
            .filter(|record| record.session_id == session_id)
            .filter(|record| record.kind == TurnKind::Foreground)
            .filter(|record| {
                record
                    .host_task_ids
                    .iter()
                    .any(|existing| existing == host_task_id)
            })
            .max_by_key(|record| record.started_at_ms)
            .map(|record| record.turn_id.clone())
    }

    /// Turn id of the foreground successor that is still running or waiting
    /// for the superseded turn's UA boundary.
    ///
    /// Used by the force-finish handoff path: a superseded turn may complete a
    /// delegated tool call while its successor is queued (the supersede driver
    /// is still waiting for the UA boundary) or already running. The result
    /// must merge into that successor instead of starting a `U*` round.
    pub(crate) fn running_foreground_turn(&self, session_id: &str) -> Option<String> {
        let state = self.lock();
        let session = state.sessions.get(session_id)?;
        let candidates = [session.current.clone(), session.queued.clone()];
        candidates.into_iter().flatten().find(|turn_id| {
            state
                .turns
                .get(turn_id)
                .map(|record| {
                    matches!(
                        record.status,
                        DuplexTurnStatus::Accepted
                            | DuplexTurnStatus::Running
                            | DuplexTurnStatus::InputRequired
                    )
                })
                .unwrap_or(false)
        })
    }

    /// Whether a newer foreground turn is running or queued behind
    /// `source_turn_id`. Late worker results merge into that turn instead of
    /// being published immediately.
    pub(crate) fn has_running_or_queued_successor(
        &self,
        session_id: &str,
        source_turn_id: &str,
    ) -> bool {
        let state = self.lock();
        let Some(session) = state.sessions.get(session_id) else {
            return false;
        };
        let candidates = [session.current.clone(), session.queued.clone()];
        candidates.into_iter().flatten().any(|turn_id| {
            turn_id != source_turn_id
                && state
                    .turns
                    .get(&turn_id)
                    .map(|record| {
                        matches!(
                            record.status,
                            DuplexTurnStatus::Accepted
                                | DuplexTurnStatus::Running
                                | DuplexTurnStatus::InputRequired
                        )
                    })
                    .unwrap_or(false)
        })
    }

    /// 把已完成的 **local async** 结果路由到 turn runtime。
    ///
    /// local async 工具会立即返回 `accepted`，真实 DA 结果到达时原 turn 往往
    /// 已是 `COMPLETED`。如果存在运行中或排队的后继前台 turn，就把真实结果
    /// 排队给它的 late-result 合并 rail，由 rail 替换后继上下文中的 `accepted`
    /// T，最终只播报一句合并回答；否则调用方沿用既有的 `U*` 后台完成行为。
    ///
    /// `outputs` 是完成组里每个调用的 `(宿主 tool call id, 真实结果文本)`。
    pub fn route_late_async_result(
        &self,
        session_id: &str,
        source_turn_id: &str,
        tool_name: &str,
        user_query: Option<&str>,
        outputs: &[(String, String)],
    ) -> LateAsyncRoute {
        if session_id.trim().is_empty() || source_turn_id.trim().is_empty() || outputs.is_empty() {
            return LateAsyncRoute::NotRouted;
        }
        let (status, policy) = {
            let state = self.lock();
            let Some(record) = state.turns.get(source_turn_id) else {
                return LateAsyncRoute::NotRouted;
            };
            if record.session_id != session_id {
                return LateAsyncRoute::NotRouted;
            }
            (record.status, record.config.late_result_policy)
        };
        if matches!(status, DuplexTurnStatus::Cancelled) {
            return LateAsyncRoute::Suppressed;
        }
        let barge = matches!(
            status,
            DuplexTurnStatus::Superseding
                | DuplexTurnStatus::Superseded
                | DuplexTurnStatus::Completed
                | DuplexTurnStatus::Failed
        );
        if !barge {
            // The owning turn is still running: keep the existing same-turn
            // one-speak `U*` path.
            return LateAsyncRoute::NotRouted;
        }
        if !self.has_running_or_queued_successor(session_id, source_turn_id) {
            return LateAsyncRoute::NotRouted;
        }
        match policy {
            DuplexLateResultPolicy::Background => return LateAsyncRoute::NotRouted,
            DuplexLateResultPolicy::Drop => return LateAsyncRoute::Suppressed,
            DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge => {}
        }
        let background_on_miss = matches!(policy, DuplexLateResultPolicy::Auto);
        let mut queued = 0usize;
        for (call_id, output) in outputs {
            if call_id.trim().is_empty() {
                continue;
            }
            LateToolResultStore::put(LateToolResult {
                session_id: session_id.to_string(),
                call_id: call_id.clone(),
                tool_name: tool_name.to_string(),
                user_query: user_query.map(str::to_string),
                output: output.clone(),
                source_turn_id: source_turn_id.to_string(),
                background_on_miss,
                mode: LateResultMode::ReplaceAccepted,
                append_at_tail: false,
            });
            queued += 1;
        }
        if queued == 0 {
            return LateAsyncRoute::NotRouted;
        }
        log::info!(
            "[duplex-turn] late async result queued for successor session={} source={} calls={}",
            session_id,
            source_turn_id,
            outputs.len()
        );
        LateAsyncRoute::MergeQueued
    }

    /// Run one admitted foreground/background turn.
    async fn run_turn(self: &Arc<Self>, turn_id: &str) {
        let started = {
            let mut state = self.lock();
            let Some(record) = state.turns.get(turn_id) else {
                return;
            };
            if record.kind == TurnKind::BackgroundCompletion
                && session_busy_for_background(&state, &record.session_id, turn_id)
            {
                return;
            }
            let record = state.turns.get_mut(turn_id).expect("turn exists");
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
        self.emit(base_event(
            "TURN_STARTED",
            turn_id,
            &session_id,
            json!({ "kind": context.kind.as_str() }),
        ))
        .await;

        let outcome = tokio::select! {
            biased;
            _ = cancel.cancelled() => None,
            result = executor.run_turn(context) => Some(result),
        };
        match outcome {
            Some(Ok(output)) => self.complete_turn(turn_id, output).await,
            Some(Err(error)) => self.fail_turn(turn_id, error).await,
            None => {}
        }
    }

    async fn complete_turn(self: &Arc<Self>, turn_id: &str, output: Value) {
        let (events, drain_session) = {
            let mut state = self.lock();
            let now = now_ms();
            let is_current_foreground = state
                .turns
                .get(turn_id)
                .map(|record| {
                    record.kind == TurnKind::Foreground
                        && state
                            .sessions
                            .get(&record.session_id)
                            .and_then(|session| session.current.as_deref())
                            == Some(turn_id)
                })
                .unwrap_or(false);
            let Some(record) = state.turns.get_mut(turn_id) else {
                return;
            };
            match record.status {
                DuplexTurnStatus::Running => {
                    record.status = DuplexTurnStatus::Completed;
                    record.output = Some(output.clone());
                    record.updated_at_ms = now;
                    record.delivered = true;
                    record.mark_done();
                    let drain = is_current_foreground.then(|| record.session_id.clone());
                    (
                        vec![
                            merged_event(record, Some(&output), false),
                            completed_event(record),
                        ],
                        drain,
                    )
                }
                DuplexTurnStatus::Superseding => {
                    record.status = DuplexTurnStatus::Superseded;
                    record.supersede_mode = Some(SupersedeMode::Cooperative);
                    record.output = Some(output);
                    record.updated_at_ms = now;
                    record.delivered = true;
                    record.mark_done();
                    (
                        vec![superseded_event(record, SupersedeMode::Cooperative)],
                        None,
                    )
                }
                _ => (Vec::new(), None),
            }
        };
        for event in events {
            self.emit(event).await;
        }
        if let Some(session_id) = drain_session {
            self.retire_merge_window(&session_id, turn_id).await;
            self.publish_unmerged_late_results(&session_id);
        }
        self.schedule_waiting_background(turn_id);
    }

    async fn fail_turn(self: &Arc<Self>, turn_id: &str, error: BaseError) {
        let (events, drain_session) = {
            let mut state = self.lock();
            let now = now_ms();
            let is_current_foreground = state
                .turns
                .get(turn_id)
                .map(|record| {
                    record.kind == TurnKind::Foreground
                        && state
                            .sessions
                            .get(&record.session_id)
                            .and_then(|session| session.current.as_deref())
                            == Some(turn_id)
                })
                .unwrap_or(false);
            let Some(record) = state.turns.get_mut(turn_id) else {
                return;
            };
            match record.status {
                DuplexTurnStatus::Running => {
                    record.status = DuplexTurnStatus::Failed;
                    record.error = Some(error.to_dict());
                    record.updated_at_ms = now;
                    record.delivered = true;
                    record.mark_done();
                    let drain = is_current_foreground.then(|| record.session_id.clone());
                    (vec![failed_event(record)], drain)
                }
                DuplexTurnStatus::Superseding => {
                    record.status = DuplexTurnStatus::Superseded;
                    record.supersede_mode = Some(SupersedeMode::Cooperative);
                    record.error = Some(error.to_dict());
                    record.updated_at_ms = now;
                    record.delivered = true;
                    record.mark_done();
                    (
                        vec![superseded_event(record, SupersedeMode::Cooperative)],
                        None,
                    )
                }
                _ => (Vec::new(), None),
            }
        };
        for event in events {
            self.emit(event).await;
        }
        if let Some(session_id) = drain_session {
            self.retire_merge_window(&session_id, turn_id).await;
            self.publish_unmerged_late_results(&session_id);
        }
        self.schedule_waiting_background(turn_id);
    }

    /// 一次停掉语音会话内的当前轮、排队轮和等候拒识判定的旧轮。
    /// 逐个异步取消会在取消当前轮时错误地启动下一轮。
    pub(crate) fn stop_voice_session(&self, session_id: &str) {
        let cancelled = {
            let mut state = self.lock();
            state.sessions.remove(session_id);
            let mut cancelled = Vec::new();
            state.turns.retain(|_, record| {
                if record.session_id != session_id {
                    return true;
                }
                if !record.status.is_terminal() {
                    record.cancel.cancel();
                    record.mark_done();
                    cancelled.push((record.executor.clone(), record.context.clone()));
                }
                false
            });
            cancelled
        };
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            for (executor, context) in cancelled {
                runtime.spawn(async move {
                    executor
                        .cancel_turn(&context, TurnCancelReason::Explicit)
                        .await;
                });
            }
        }
    }

    /// 查询被当前拒识轮暂时接管的前台轮次。
    pub(crate) fn superseded_turn_id(&self, reject_turn_id: &str) -> Option<String> {
        let state = self.lock();
        let reject = state.turns.get(reject_turn_id)?;
        if !self.restore_on_reject {
            return None;
        }
        reject.supersedes.clone()
    }

    /// 新 turn 首段 FC reject 时，恢复被它 supersede、尚未播报的前台 turn。
    ///
    /// 返回 `(old_turn_id, still_running)`：`still_running=true` 时调用方应把
    /// runtime 的 current_turn_id 指回老 turn；`false` 表示老 turn 已结束，
    /// 这里补发了它存下的输出/错误事件。
    pub(crate) async fn release_superseded_turn(
        self: &Arc<Self>,
        session_id: &str,
        reject_turn_id: &str,
    ) -> Option<(String, bool)> {
        let (events, released) = {
            let mut state = self.lock();
            let (release_enabled, old_id) = {
                let reject = state.turns.get(reject_turn_id)?;
                if reject.session_id != session_id
                    || state.sessions.get(session_id)?.current.as_deref() != Some(reject_turn_id)
                {
                    return None;
                }
                (self.restore_on_reject, reject.supersedes.clone()?)
            };
            if !release_enabled {
                return None;
            }
            let old_status = state.turns.get(&old_id).map(|record| record.status)?;
            match old_status {
                DuplexTurnStatus::Superseding => {
                    let old = state.turns.get_mut(&old_id).expect("old turn exists");
                    old.status = DuplexTurnStatus::Running;
                    old.supersede_mode = None;
                    old.superseded_by = None;
                    // 恢复后允许下一次 supersede 重新 spawn driver；否则新 turn
                    // 会永远留在 queued，既不建档也不启动。
                    old.supersede_driver_started = false;
                    old.updated_at_ms = now_ms();
                    let session = state.sessions.entry(session_id.to_string()).or_default();
                    if session.queued.as_deref() == Some(reject_turn_id) {
                        session.queued = None;
                    }
                    session.current = Some(old_id.clone());
                    (Vec::new(), Some((old_id.clone(), true)))
                }
                DuplexTurnStatus::Superseded => {
                    let old = state.turns.get_mut(&old_id).expect("old turn exists");
                    let output = old.output.take();
                    let events = if let Some(output) = output {
                        vec![
                            merged_event(old, Some(&output), false),
                            completed_event(old),
                        ]
                    } else if old.error.is_some() {
                        vec![failed_event(old)]
                    } else {
                        Vec::new()
                    };
                    let session = state.sessions.entry(session_id.to_string()).or_default();
                    if session.current.as_deref() == Some(reject_turn_id) {
                        session.current = None;
                    }
                    (events, Some((old_id.clone(), false)))
                }
                _ => (Vec::new(), None),
            }
        };
        if let Some((old_id, still_running)) = &released {
            if *still_running
                && crate::duplexagent::react::merge_window::owner(session_id).is_some()
            {
                // 把 merge window 重新交给恢复的老 turn：链式 supersede 时，
                // 更早 turn 的 T 可能还在这个窗口里，老 turn 的第二段 FC 需要取到。
                merge_window_record_supersede(session_id, old_id, [], []);
            }
        }
        for event in events {
            self.emit(event).await;
        }
        released
    }

    /// 前台结束/失败或后台结束后唤醒等待项；run_turn 会再次原子检查空闲状态。
    fn schedule_waiting_background(self: &Arc<Self>, completed_id: &str) {
        let next = {
            let state = self.lock();
            let Some(completed) = state.turns.get(completed_id) else {
                return;
            };
            state
                .turns
                .values()
                .filter(|t| {
                    t.session_id == completed.session_id
                        && t.kind == TurnKind::BackgroundCompletion
                        && t.status == DuplexTurnStatus::Accepted
                })
                .min_by_key(|t| t.started_at_ms)
                .map(|t| t.turn_id.clone())
        };
        if let Some(next) = next {
            let registry = Arc::clone(self);
            tokio::spawn(async move {
                registry.run_turn(&next).await;
            });
        }
    }

    /// 没有进入第二次模型调用（直接回答、失败等）也必须关窗；剩余结果走已有迟到策略。
    async fn retire_merge_window(&self, session_id: &str, turn_id: &str) {
        let (returned, _) = merge_window_close(session_id, turn_id, 0).await;
        let background_on_miss =
            self.late_result_policy(Some(turn_id)) == DuplexLateResultPolicy::Auto;
        for result in returned {
            LateToolResultStore::put(LateToolResult {
                session_id: session_id.to_string(),
                call_id: result.call_id,
                tool_name: result.tool_name,
                output: result.output,
                user_query: None,
                source_turn_id: turn_id.to_string(),
                background_on_miss,
                mode: LateResultMode::ToolResult,
                append_at_tail: false,
            });
        }
    }

    /// A foreground turn committed without consuming every queued late result:
    /// deliver the rest as `U*` (AUTO/BACKGROUND) or drop them (MERGE/DROP).
    fn publish_unmerged_late_results(self: &Arc<Self>, session_id: &str) {
        for entry in LateToolResultStore::take_all(session_id) {
            if entry.background_on_miss {
                self.start_background_completion(
                    &entry.source_turn_id,
                    &entry.background_payload(),
                );
            } else {
                log::info!(
                    "[duplex-turn] late result dropped (merge missed, no background) \
                     session={} callId={}",
                    session_id,
                    entry.call_id
                );
            }
        }
    }

    /// Append an input to a live turn. A turn that is superseding or terminal
    /// rejects the input.
    pub async fn send_input(&self, turn_id: &str, message: Value) -> Result<(), BaseError> {
        let (executor, context) = {
            let mut state = self.lock();
            let Some(record) = state.turns.get_mut(turn_id) else {
                return Err(turn_error(
                    "TURN_NOT_FOUND",
                    format!("turn '{turn_id}' does not exist"),
                ));
            };
            if record.status == DuplexTurnStatus::Superseding || record.status.is_terminal() {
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

    /// Explicit cancel: first writer wins. This is a hard stop and never
    /// produces a late-result U*.
    pub async fn cancel_turn(self: &Arc<Self>, turn_id: &str) -> Result<bool, BaseError> {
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
            record.mark_done();
            let session_id = record.session_id.clone();
            let executor = Arc::clone(&record.executor);
            let context = record.context.clone();
            if let Some(session) = state.sessions.get_mut(&session_id) {
                if session.current.as_deref() == Some(turn_id) {
                    session.current = None;
                }
                if session.queued.as_deref() == Some(turn_id) {
                    session.queued = None;
                }
            }
            (executor, context, session_id)
        };
        let (executor, context, session_id) = cancel_data;
        executor
            .cancel_turn(&context, TurnCancelReason::Explicit)
            .await;

        let events = {
            let state = self.lock();
            let mut events = Vec::new();
            if let Some(record) = state.turns.get(turn_id) {
                events.push(cancelled_event(record));
            }
            events
        };
        for event in events {
            self.emit(event).await;
        }

        // If a queued foreground turn was waiting, start it now.
        let next = {
            let mut state = self.lock();
            let session = state.sessions.entry(session_id.clone()).or_default();
            let next = session.queued.take();
            if session.current.is_none() {
                session.current = next.clone();
            }
            next
        };
        if let Some(next) = next {
            self.run_turn(&next).await;
        }
        self.schedule_waiting_background(turn_id);
        Ok(true)
    }

    /// Record a React host task id for a turn.
    pub fn note_host_task(&self, turn_id: &str, host_task_id: &str) {
        if host_task_id.trim().is_empty() {
            return;
        }
        let mut state = self.lock();
        if let Some(record) = state.turns.get_mut(turn_id) {
            if !record.status.is_terminal() && !record.host_task_ids.iter().any(|id| id == host_task_id)
            {
                record.host_task_ids.push(host_task_id.to_string());
            }
        }
    }

    /// Snapshot of one turn (sweeps expired records first).
    pub fn turn_status(&self, turn_id: &str) -> Option<DuplexTurnSnapshot> {
        let mut state = self.lock();
        sweep_locked(&mut state, now_ms());
        state.turns.get(turn_id).map(TurnRecord::snapshot)
    }

    /// Late-result policy configured for a turn (`Auto` when unknown).
    pub(crate) fn late_result_policy(&self, turn_id: Option<&str>) -> DuplexLateResultPolicy {
        let Some(turn_id) = turn_id else {
            return DuplexLateResultPolicy::default();
        };
        self.lock()
            .turns
            .get(turn_id)
            .map(|record| record.config.late_result_policy)
            .unwrap_or_default()
    }

    /// Current status of a turn, or `None` when it is unknown/swept.
    pub(crate) fn turn_status_value(&self, turn_id: Option<&str>) -> Option<DuplexTurnStatus> {
        let turn_id = turn_id?;
        self.lock().turns.get(turn_id).map(|record| record.status)
    }

    /// Publish one late worker result as a background completion (`U*`) round.
    ///
    /// The round reuses the source turn's executor and configuration but never
    /// takes the foreground slot. Duplicate results for the same call id are
    /// dropped. Returns [`LateDelivery::Background`] when the turn was admitted.
    pub(crate) fn start_background_completion(
        self: &Arc<Self>,
        source_turn_id: &str,
        payload: &BackgroundDelegationCompletionPayload,
    ) -> LateDelivery {
        let query =
            BackgroundDelegationCompletionPayload::build_synthetic_user_query(Some(payload));
        self.start_background_completion_with_message(
            source_turn_id,
            payload,
            json!({"query": query}),
        )
    }

    /// Publish a late staging result (a real tool result whose turn was
    /// superseded and whose successor already finished) as a background
    /// completion round. The request carries the real result so the executor
    /// can repair the shared context's synthetic `T*`/`A*` pair before the
    /// background model call.
    pub(crate) fn start_background_completion_for_late_tool(
        self: &Arc<Self>,
        source_turn_id: &str,
        payload: &BackgroundDelegationCompletionPayload,
        query: String,
        late: &LateToolResult,
    ) -> LateDelivery {
        let message = json!({
            "query": query,
            "late_tool_result": {
                "call_id": late.call_id,
                "tool_name": late.tool_name,
                "output": late.output,
                "user_query": late.user_query,
            }
        });
        self.start_background_completion_with_message(source_turn_id, payload, message)
    }

    fn start_background_completion_with_message(
        self: &Arc<Self>,
        source_turn_id: &str,
        payload: &BackgroundDelegationCompletionPayload,
        message: Value,
    ) -> LateDelivery {
        // 请求必须先入账；是否能执行由 start_turn/run_turn 在状态锁内判定。
        let prepared = {
            let mut state = self.lock();
            let Some(source) = state.turns.get(source_turn_id) else {
                log::warn!(
                    "[duplex-turn] late result for unknown turn {} (callId={})",
                    source_turn_id,
                    payload.call_id
                );
                return LateDelivery::Dropped;
            };
            let executor = Arc::clone(&source.executor);
            let session_id = source.session_id.clone();
            let config = Arc::clone(&source.config);
            let published = state.late_published.entry(session_id.clone()).or_default();
            if !published.insert(payload.call_id.clone()) {
                log::info!(
                    "[duplex-turn] duplicate late result session={} callId={}",
                    session_id,
                    payload.call_id
                );
                return LateDelivery::Dropped;
            }
            (executor, session_id, config)
        };
        let (executor, session_id, config) = prepared;
        let mut request = DuplexTurnStartRequest::background(session_id.clone(), message);
        request.config = Some(config);
        match self.start_turn(executor, request) {
            Ok(snapshot) => {
                log::info!(
                    "[duplex-turn] late result published as background turn {} \
                     session={} callId={} tool={}",
                    snapshot.turn_id,
                    session_id,
                    payload.call_id,
                    payload.tool_name
                );
                LateDelivery::Background
            }
            Err(error) => {
                if let Some(published) = self.lock().late_published.get_mut(&session_id) {
                    published.remove(&payload.call_id);
                }
                log::warn!(
                    "[duplex-turn] failed to start background completion callId={}: {}",
                    payload.call_id,
                    error.message()
                );
                LateDelivery::Dropped
            }
        }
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
        turns.sort_by_key(|record| (record.started_at_ms, record.turn_id.clone()));
        turns.into_iter().map(TurnRecord::snapshot).collect()
    }

    /// Turn ids on `session_id` that have not reached a terminal state.
    ///
    /// Used by the late-result store: a superseded turn's stream cleanup must
    /// not drop a real T queued for a successor that is still live.
    pub(crate) fn live_turn_ids(&self, session_id: &str) -> std::collections::HashSet<String> {
        let state = self.lock();
        state
            .turns
            .values()
            .filter(|record| record.session_id == session_id && !record.status.is_terminal())
            .map(|record| record.turn_id.clone())
            .collect()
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

// Accepted 的其他后台轮不占执行槽；已登记的前台（含 Superseding）必须优先。
fn session_busy_for_background(state: &TurnState, session_id: &str, except: &str) -> bool {
    state.turns.values().any(|t| {
        t.session_id == session_id
            && t.turn_id != except
            && !t.status.is_terminal()
            && (t.kind == TurnKind::Foreground || t.status == DuplexTurnStatus::Running)
    })
}

async fn wait_for_done(done_rx: &mut watch::Receiver<bool>) {
    loop {
        if *done_rx.borrow() {
            return;
        }
        if done_rx.changed().await.is_err() {
            return;
        }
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
            .min_by_key(|record| (record.updated_at_ms, record.turn_id.clone()))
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
    let live_sessions: HashSet<String> =
        state.turns.values().map(|record| record.session_id.clone()).collect();
    state
        .sessions
        .retain(|session_id, _| live_sessions.contains(session_id));
    let stale_sessions: Vec<String> = state
        .late_published
        .keys()
        .filter(|session_id| !live_sessions.contains(*session_id))
        .cloned()
        .collect();
    for session_id in stale_sessions {
        state.late_published.remove(&session_id);
        LateToolResultStore::clear_session(&session_id);
    }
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
            "reason": "unspecified",
            "workers": record.worker_task_ids,
        })
    } else {
        json!({
            "suppressed": false,
            "output": output.cloned().unwrap_or(Value::Null),
            "workers": record.worker_task_ids,
            // Background completion turns are spoken as a separate
            // `[后台完成]` broadcast by the host.
            "background": record.kind == TurnKind::BackgroundCompletion,
        })
    };
    base_event("TURN_MERGED", &record.turn_id, &record.session_id, payload)
}

fn completed_event(record: &TurnRecord) -> Value {
    base_event(
        "TURN_COMPLETED",
        &record.turn_id,
        &record.session_id,
        json!({"status": record.status.as_str(), "kind": record.kind.as_str()}),
    )
}

fn failed_event(record: &TurnRecord) -> Value {
    base_event(
        "TURN_FAILED",
        &record.turn_id,
        &record.session_id,
        json!({"error": record.error.clone().unwrap_or(Value::Null), "kind": record.kind.as_str()}),
    )
}

fn cancelled_event(record: &TurnRecord) -> Value {
    base_event(
        "TURN_CANCELLED",
        &record.turn_id,
        &record.session_id,
        json!({"reason": "explicit", "kind": record.kind.as_str()}),
    )
}

fn superseded_event(record: &TurnRecord, mode: SupersedeMode) -> Value {
    base_event(
        "TURN_SUPERSEDED",
        &record.turn_id,
        &record.session_id,
        json!({
            "supersededBy": record.superseded_by,
            "mode": mode.as_str(),
            "reason": "new_user_turn",
            "silent": true,
            "kind": record.kind.as_str(),
        }),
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

/// A late worker result delivery record. Kept here so the team runner can
/// report the routing decision without depending on the registration lifecycle.
#[derive(Debug, Clone)]
pub struct LateResultRecord {
    pub turn_id: String,
    pub worker_task_id: String,
    pub delivery: LateDelivery,
}

#[cfg(test)]
mod tests;
