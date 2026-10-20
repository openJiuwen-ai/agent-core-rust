use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::common::exception::{build_error, BaseError, StatusCode};

use super::events::{TeamEventSink, TeamExecutionEvent, TeamExecutionEventType};
use super::observer::TeamExecutionObserver;
use super::task::{
    LatePolicy, TeamCancelReason, TeamExecutionErrorCode, TeamExecutionHandle,
    TeamExecutionSnapshot, TeamExecutionStatus, TeamStartRequest,
};

const DEFAULT_TTL_MS: i64 = 600_000;
/// Upper bound on retained team task records. Terminal records are evicted
/// oldest-first when the ledger is full; all-running ledgers reject new turns.
pub const MAX_TEAM_TASKS: usize = 1_024;

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn team_error(code: TeamExecutionErrorCode, message: impl Into<String>) -> BaseError {
    build_error(
        StatusCode::Error,
        format!("{}: {}", code.as_str(), message.into()),
    )
}

/// Host-provided execution body: run one team turn.
#[async_trait]
pub trait TeamRunner: Send + Sync {
    async fn run(&self, session_id: &str, message: Value) -> Result<Value, BaseError>;

    /// Called after a cancelled/timed-out run future has been dropped.
    ///
    /// The host uses this to release anything the run set up (e.g. the team
    /// runtime's per-session binding). It runs outside the ledger lock and
    /// after the `run` future is gone, so team locks are no longer held.
    async fn on_cancelled(&self, _session_id: &str) {}
}

struct TaskRecord {
    task_id: String,
    team_id: String,
    session_id: String,
    supervisor_id: String,
    message: Value,
    runner: Arc<dyn TeamRunner>,
    status: TeamExecutionStatus,
    result: Option<Value>,
    worker_results: Vec<(String, Value)>,
    worker_errors: Vec<(String, Value)>,
    /// Agents whose `on_agent_start` was correlated with this turn. An end
    /// callback for anything else (e.g. a non-team call reusing the session
    /// id) is ignored instead of being reported as late.
    started_agents: HashSet<String>,
    started_at_ms: i64,
    deadline_ms: Option<u64>,
    deadline_at_ms: Option<i64>,
    updated_at_ms: i64,
    order: u64,
    cancel: CancellationToken,
    cancel_reason: Option<TeamCancelReason>,
}

impl TaskRecord {
    fn to_snapshot(&self) -> TeamExecutionSnapshot {
        TeamExecutionSnapshot {
            task_id: self.task_id.clone(),
            team_id: self.team_id.clone(),
            session_id: self.session_id.clone(),
            status: self.status,
            started_at_ms: self.started_at_ms,
            deadline_ms: self.deadline_ms,
        }
    }

    fn role_for(&self, agent_id: &str) -> String {
        if agent_id == self.supervisor_id {
            "supervisor".to_string()
        } else {
            "worker".to_string()
        }
    }
}

struct ExecutionState {
    tasks: HashMap<String, TaskRecord>,
    active_by_session: HashMap<String, String>,
    released_sessions: HashSet<String>,
    next_task_id: u64,
    next_order: u64,
}

/// Process-level team execution ledger.
pub struct TeamExecutionService {
    state: Mutex<ExecutionState>,
    event_sink: RwLock<Option<Arc<dyn TeamEventSink>>>,
    late_policy: RwLock<LatePolicy>,
}

static GLOBAL_SERVICE: OnceLock<TeamExecutionService> = OnceLock::new();

impl TeamExecutionService {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(ExecutionState {
                tasks: HashMap::new(),
                active_by_session: HashMap::new(),
                released_sessions: HashSet::new(),
                next_task_id: 0,
                next_order: 0,
            }),
            event_sink: RwLock::new(None),
            late_policy: RwLock::new(LatePolicy::Drop),
        }
    }

    pub fn global() -> &'static Self {
        GLOBAL_SERVICE.get_or_init(Self::new)
    }

    pub fn set_event_sink(&self, sink: Option<Arc<dyn TeamEventSink>>) {
        let mut guard = self
            .event_sink
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = sink;
    }

    pub fn set_late_policy(&self, policy: LatePolicy) {
        let mut guard = self
            .late_policy
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = policy;
    }

    fn late_policy(&self) -> LatePolicy {
        *self
            .late_policy
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ExecutionState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Publish an event outside the ledger lock.
    fn publish(&self, event: TeamExecutionEvent) {
        let sink = self
            .event_sink
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(sink) = sink {
            sink.publish(event);
        }
    }

    fn publish_team_event(
        &self,
        event_type: TeamExecutionEventType,
        task_id: &str,
        team_id: &str,
        session_id: &str,
        agent_id: Option<&str>,
        role: Option<&str>,
        payload: Value,
    ) {
        self.publish(TeamExecutionEvent {
            event_type,
            task_id: Some(task_id.to_string()),
            team_id: team_id.to_string(),
            session_id: session_id.to_string(),
            agent_id: agent_id.map(str::to_string),
            role: role.map(str::to_string),
            payload,
            ts_ms: now_ms(),
        });
    }

    /// Register a team turn and return immediately. The caller spawns
    /// [`Self::run_task`] on a tokio runtime.
    pub fn start(
        &self,
        runner: Arc<dyn TeamRunner>,
        request: TeamStartRequest,
    ) -> Result<TeamExecutionHandle, BaseError> {
        if request.team_id.trim().is_empty()
            || request.session_id.trim().is_empty()
            || request.supervisor_id.trim().is_empty()
        {
            return Err(team_error(
                TeamExecutionErrorCode::InvalidRequest,
                "teamId/sessionId/supervisorId are required",
            ));
        }
        let session_id = request.session_id.clone();
        let now = now_ms();
        let mut state = self.lock();

        if state.released_sessions.contains(&session_id) {
            return Err(team_error(
                TeamExecutionErrorCode::SessionReleased,
                "session has been released",
            ));
        }
        if state.active_by_session.contains_key(&session_id) {
            return Err(team_error(
                TeamExecutionErrorCode::Busy,
                "session already has a running team turn",
            ));
        }

        if state.tasks.len() >= MAX_TEAM_TASKS {
            let evict = state
                .tasks
                .values()
                .filter(|task| task.status.is_terminal())
                .min_by_key(|task| (task.updated_at_ms, task.order))
                .map(|task| task.task_id.clone());
            match evict {
                Some(task_id) => {
                    state.tasks.remove(&task_id);
                }
                None => {
                    return Err(team_error(
                        TeamExecutionErrorCode::CapacityExceeded,
                        format!("team task ledger is full ({MAX_TEAM_TASKS})"),
                    ))
                }
            }
        }

        state.next_task_id += 1;
        state.next_order += 1;
        let task_id = format!("team_{}", state.next_task_id);
        let deadline_at_ms = request
            .deadline_ms
            .map(|deadline| now.saturating_add(deadline as i64));
        let record = TaskRecord {
            task_id: task_id.clone(),
            team_id: request.team_id,
            session_id: session_id.clone(),
            supervisor_id: request.supervisor_id,
            message: request.message,
            runner,
            status: TeamExecutionStatus::Accepted,
            result: None,
            worker_results: Vec::new(),
            worker_errors: Vec::new(),
            started_agents: HashSet::new(),
            started_at_ms: now,
            deadline_ms: request.deadline_ms,
            deadline_at_ms,
            updated_at_ms: now,
            order: state.next_order,
            cancel: CancellationToken::new(),
            cancel_reason: None,
        };
        state.active_by_session.insert(session_id, task_id.clone());
        state.tasks.insert(task_id.clone(), record);

        Ok(TeamExecutionHandle {
            task_id,
            status: TeamExecutionStatus::Accepted,
        })
    }

    /// Run one team turn. Hosts spawn this after `start`; it never holds the
    /// ledger lock across an await.
    pub async fn run_task(&self, task_id: &str) {
        let started = {
            let mut state = self.lock();
            let Some(task) = state.tasks.get_mut(task_id) else {
                return;
            };
            if task.status != TeamExecutionStatus::Accepted {
                return;
            }
            task.status = TeamExecutionStatus::Running;
            task.updated_at_ms = now_ms();
            Some((
                task.runner.clone(),
                task.message.clone(),
                task.session_id.clone(),
                task.team_id.clone(),
                task.supervisor_id.clone(),
                task.cancel.clone(),
            ))
        };
        let Some((runner, message, session_id, team_id, supervisor_id, cancel)) = started else {
            return;
        };

        self.publish_team_event(
            TeamExecutionEventType::TeamStarted,
            task_id,
            &team_id,
            &session_id,
            None,
            None,
            json!({ "supervisorId": supervisor_id }),
        );

        // Keep the select in its own expression: when the token wins, the
        // runner future is dropped before `on_cancelled` runs, so hosts that
        // lock their own run state there cannot deadlock against it.
        let outcome = tokio::select! {
            result = runner.run(&session_id, message) => Some(result),
            _ = cancel.cancelled() => None,
        };

        match outcome {
            Some(Ok(value)) => self.complete_task(task_id, value).await,
            Some(Err(error)) => self.fail_task(task_id, error).await,
            None => {
                // The canceller (cancel/release/sweep) already recorded the
                // terminal state and emitted TEAM_CANCELLED/TEAM_FAILED.
                self.release_active(task_id, &session_id);
                runner.on_cancelled(&session_id).await;
            }
        }
    }

    fn release_active(&self, task_id: &str, session_id: &str) {
        let mut state = self.lock();
        if state
            .active_by_session
            .get(session_id)
            .map(|active| active == task_id)
            .unwrap_or(false)
        {
            state.active_by_session.remove(session_id);
        }
    }

    async fn complete_task(&self, task_id: &str, value: Value) {
        let completed = {
            let mut state = self.lock();
            let Some(task) = state.tasks.get_mut(task_id) else {
                return;
            };
            if task.status != TeamExecutionStatus::Running {
                let late = (
                    task.team_id.clone(),
                    task.session_id.clone(),
                    task.supervisor_id.clone(),
                );
                drop(state);
                self.publish_late(task_id, &late.0, &late.1, &late.2, "supervisor", Ok(value));
                return;
            }
            task.status = TeamExecutionStatus::Completed;
            task.result = Some(value.clone());
            task.updated_at_ms = now_ms();
            let workers = task.worker_results.clone();
            let errors = task.worker_errors.clone();
            let session_id = task.session_id.clone();
            let team_id = task.team_id.clone();
            state.active_by_session.remove(&session_id);
            (team_id, session_id, value, workers, errors)
        };

        let (team_id, session_id, output, workers, errors) = completed;
        self.publish_team_event(
            TeamExecutionEventType::TeamMerged,
            task_id,
            &team_id,
            &session_id,
            None,
            None,
            json!({
                "output": output,
                "workers": workers_json(&workers),
                "errors": errors_json(&errors),
            }),
        );
        self.publish_team_event(
            TeamExecutionEventType::TeamCompleted,
            task_id,
            &team_id,
            &session_id,
            None,
            None,
            json!({ "status": "COMPLETED" }),
        );
    }

    async fn fail_task(&self, task_id: &str, error: BaseError) {
        let failed = {
            let mut state = self.lock();
            let Some(task) = state.tasks.get_mut(task_id) else {
                return;
            };
            if task.status != TeamExecutionStatus::Running {
                let late = (
                    task.team_id.clone(),
                    task.session_id.clone(),
                    task.supervisor_id.clone(),
                );
                drop(state);
                self.publish_late(
                    task_id,
                    &late.0,
                    &late.1,
                    &late.2,
                    "supervisor",
                    Err(error.to_dict()),
                );
                return;
            }
            task.status = TeamExecutionStatus::Failed;
            task.updated_at_ms = now_ms();
            let session_id = task.session_id.clone();
            let team_id = task.team_id.clone();
            state.active_by_session.remove(&session_id);
            (team_id, session_id)
        };

        let (team_id, session_id) = failed;
        self.publish_team_event(
            TeamExecutionEventType::TeamFailed,
            task_id,
            &team_id,
            &session_id,
            None,
            None,
            json!({ "error": error.to_dict() }),
        );
    }

    pub fn cancel(&self, task_id: &str, reason: TeamCancelReason) -> Result<bool, BaseError> {
        let event = {
            let mut state = self.lock();
            let Some(task) = state.tasks.get_mut(task_id) else {
                return Err(team_error(
                    TeamExecutionErrorCode::NotFound,
                    format!("unknown taskId: {task_id}"),
                ));
            };
            if task.status.is_terminal() {
                return Ok(false);
            }
            task.status = TeamExecutionStatus::Cancelled;
            task.cancel_reason = Some(reason);
            task.updated_at_ms = now_ms();
            task.cancel.cancel();
            let session_id = task.session_id.clone();
            let team_id = task.team_id.clone();
            state.active_by_session.remove(&session_id);
            (team_id, session_id)
        };
        self.publish_team_event(
            TeamExecutionEventType::TeamCancelled,
            task_id,
            &event.0,
            &event.1,
            None,
            None,
            json!({ "reason": reason.as_str() }),
        );
        Ok(true)
    }

    pub fn status(&self, task_id: &str) -> Option<TeamExecutionStatus> {
        self.lock().tasks.get(task_id).map(|task| task.status)
    }

    pub fn result(&self, task_id: &str) -> Option<Value> {
        self.lock()
            .tasks
            .get(task_id)
            .and_then(|task| task.result.clone())
    }

    pub fn list_open(&self, session_id: &str) -> Vec<TeamExecutionSnapshot> {
        let state = self.lock();
        let mut open: Vec<&TaskRecord> = state
            .tasks
            .values()
            .filter(|task| {
                task.session_id == session_id
                    && matches!(
                        task.status,
                        TeamExecutionStatus::Accepted | TeamExecutionStatus::Running
                    )
            })
            .collect();
        open.sort_by_key(|task| task.order);
        open.into_iter().map(TaskRecord::to_snapshot).collect()
    }

    pub fn release_session(&self, session_id: &str) -> Result<(), BaseError> {
        let cancelled = {
            let mut state = self.lock();
            if state.released_sessions.contains(session_id) {
                return Ok(());
            }
            state.released_sessions.insert(session_id.to_string());
            state.active_by_session.remove(session_id);
            let now = now_ms();
            let mut cancelled = Vec::new();
            for task in state.tasks.values_mut() {
                if task.session_id == session_id && !task.status.is_terminal() {
                    task.status = TeamExecutionStatus::Cancelled;
                    task.cancel_reason = Some(TeamCancelReason::SessionRelease);
                    task.updated_at_ms = now;
                    task.cancel.cancel();
                    cancelled.push((task.task_id.clone(), task.team_id.clone()));
                }
            }
            cancelled
        };
        for (task_id, team_id) in cancelled {
            self.publish_team_event(
                TeamExecutionEventType::TeamCancelled,
                &task_id,
                &team_id,
                session_id,
                None,
                None,
                json!({ "reason": TeamCancelReason::SessionRelease.as_str() }),
            );
        }
        Ok(())
    }

    /// Converge deadlines and TTL. Returns the number of task records changed
    /// (timed out or removed).
    pub fn sweep(&self, now_ms: i64) -> usize {
        let (timed_out, removed) = {
            let mut state = self.lock();
            let mut timed_out = Vec::new();
            for task in state.tasks.values_mut() {
                if !task.status.is_terminal()
                    && task
                        .deadline_at_ms
                        .map(|deadline| deadline <= now_ms)
                        .unwrap_or(false)
                {
                    task.status = TeamExecutionStatus::Failed;
                    task.cancel_reason = Some(TeamCancelReason::Timeout);
                    task.updated_at_ms = now_ms;
                    task.cancel.cancel();
                    timed_out.push((
                        task.task_id.clone(),
                        task.team_id.clone(),
                        task.session_id.clone(),
                    ));
                }
            }
            for (task_id, _, session_id) in &timed_out {
                if state
                    .active_by_session
                    .get(session_id)
                    .map(|active| active == task_id)
                    .unwrap_or(false)
                {
                    state.active_by_session.remove(session_id);
                }
            }

            let expired: Vec<String> = state
                .tasks
                .values()
                .filter(|task| {
                    task.status.is_terminal()
                        && task.updated_at_ms.saturating_add(DEFAULT_TTL_MS) <= now_ms
                })
                .map(|task| task.task_id.clone())
                .collect();
            let removed = expired.len();
            for task_id in expired {
                state.tasks.remove(&task_id);
            }
            (timed_out, removed)
        };
        for (task_id, team_id, session_id) in &timed_out {
            self.publish_team_event(
                TeamExecutionEventType::TeamFailed,
                task_id,
                team_id,
                session_id,
                None,
                None,
                json!({ "code": TeamExecutionErrorCode::Timeout.as_str(), "message": "team deadline exceeded" }),
            );
        }
        timed_out.len() + removed
    }

    /// Executor hook: called before `Runner::run_agent`.
    pub fn agent_started(&self, session_id: &str, agent_id: &str) -> Option<CancellationToken> {
        let event = {
            let mut state = self.lock();
            let task_id = state.active_by_session.get(session_id)?.clone();
            let task = state.tasks.get_mut(&task_id)?;
            if task.status.is_terminal() {
                return None;
            }
            task.started_agents.insert(agent_id.to_string());
            let role = task.role_for(agent_id);
            (
                task_id,
                task.team_id.clone(),
                task.session_id.clone(),
                role,
                task.cancel.clone(),
            )
        };
        self.publish_team_event(
            TeamExecutionEventType::AgentStarted,
            &event.0,
            &event.1,
            &event.2,
            Some(agent_id),
            Some(event.3.as_str()),
            json!({ "agentId": agent_id, "role": event.3 }),
        );
        Some(event.4)
    }

    /// Executor hook: called after `Runner::run_agent` returns.
    pub fn agent_finished(
        &self,
        session_id: &str,
        agent_id: &str,
        result: &Result<Value, BaseError>,
    ) {
        let active = {
            let mut state = self.lock();
            let active = state
                .active_by_session
                .get(session_id)
                .cloned()
                .and_then(|task_id| state.tasks.get_mut(&task_id).map(|task| (task_id, task)));
            match active {
                Some((task_id, task)) => {
                    if !task.started_agents.contains(agent_id) {
                        // Not correlated with this turn (e.g. a non-team agent
                        // sharing the session id): leave the ledger untouched.
                        None
                    } else if task.status.is_terminal() {
                        let role = task.role_for(agent_id);
                        let late = (task.team_id.clone(), task.session_id.clone(), role.clone());
                        Some(Err((task_id, late, role)))
                    } else {
                        let role = task.role_for(agent_id);
                        match result {
                            Ok(value) => {
                                if role == "worker" {
                                    task.worker_results
                                        .push((agent_id.to_string(), value.clone()));
                                }
                                let event = (
                                    TeamExecutionEventType::AgentCompleted,
                                    task_id,
                                    task.team_id.clone(),
                                    task.session_id.clone(),
                                    role.clone(),
                                    json!({ "agentId": agent_id, "role": role, "result": value }),
                                );
                                Some(Ok(event))
                            }
                            Err(error) => {
                                if role == "worker" {
                                    task.worker_errors
                                        .push((agent_id.to_string(), json!(error.to_dict())));
                                }
                                let event = (
                                    TeamExecutionEventType::AgentFailed,
                                    task_id,
                                    task.team_id.clone(),
                                    task.session_id.clone(),
                                    role.clone(),
                                    json!({ "agentId": agent_id, "role": role, "error": error.to_dict() }),
                                );
                                Some(Ok(event))
                            }
                        }
                    }
                }
                None => None,
            }
        };

        match active {
            Some(Ok((event_type, task_id, team_id, session, role, payload))) => {
                self.publish_team_event(
                    event_type,
                    &task_id,
                    &team_id,
                    &session,
                    Some(agent_id),
                    Some(role.as_str()),
                    payload,
                );
            }
            Some(Err((task_id, late, role))) => {
                let value = match result {
                    Ok(value) => Ok(value.clone()),
                    Err(error) => Err(json!(error.to_dict())),
                };
                self.publish_late(&task_id, &late.0, &late.1, &late.2, &role, value);
            }
            None => {
                // The active slot was cleared by cancel/release; surface a late
                // result only for an agent that was actually started under a
                // turn (so unrelated single-agent calls stay silent).
                let late = {
                    let state = self.lock();
                    state
                        .tasks
                        .values()
                        .filter(|task| {
                            task.session_id == session_id && task.started_agents.contains(agent_id)
                        })
                        .max_by_key(|task| task.order)
                        .map(|task| {
                            (
                                task.task_id.clone(),
                                task.team_id.clone(),
                                task.session_id.clone(),
                                task.role_for(agent_id),
                            )
                        })
                };
                if let Some((task_id, team_id, session, role)) = late {
                    let value = match result {
                        Ok(value) => Ok(value.clone()),
                        Err(error) => Err(json!(error.to_dict())),
                    };
                    self.publish_late(&task_id, &team_id, &session, agent_id, &role, value);
                }
            }
        }
    }

    fn publish_late(
        &self,
        task_id: &str,
        team_id: &str,
        session_id: &str,
        agent_id: &str,
        role: &str,
        result: Result<Value, Value>,
    ) {
        let delivery = match self.late_policy() {
            LatePolicy::Drop => "drop",
            LatePolicy::Background => "background",
        };
        let payload = match result {
            Ok(value) => json!({
                "agentId": agent_id,
                "role": role,
                "delivery": delivery,
                "result": value,
            }),
            Err(error) => json!({
                "agentId": agent_id,
                "role": role,
                "delivery": delivery,
                "error": error,
            }),
        };
        self.publish_team_event(
            TeamExecutionEventType::TeamLate,
            task_id,
            team_id,
            session_id,
            Some(agent_id),
            Some(role),
            payload,
        );
    }
}

impl Default for TeamExecutionService {
    fn default() -> Self {
        Self::new()
    }
}

impl TeamExecutionObserver for TeamExecutionService {
    fn on_agent_start(&self, session_id: &str, agent_id: &str) -> Option<CancellationToken> {
        self.agent_started(session_id, agent_id)
    }

    fn on_agent_end(&self, session_id: &str, agent_id: &str, result: &Result<Value, BaseError>) {
        self.agent_finished(session_id, agent_id, result);
    }
}

/// Observer wrapper around the process-wide service. Install it from the
/// runner/JNI initialization once.
pub struct GlobalTeamExecutionObserver;

impl TeamExecutionObserver for GlobalTeamExecutionObserver {
    fn on_agent_start(&self, session_id: &str, agent_id: &str) -> Option<CancellationToken> {
        TeamExecutionService::global().agent_started(session_id, agent_id)
    }

    fn on_agent_end(&self, session_id: &str, agent_id: &str, result: &Result<Value, BaseError>) {
        TeamExecutionService::global().agent_finished(session_id, agent_id, result);
    }
}

/// Install the global service as the executor observer.
pub fn install_global_observer() {
    super::observer::set_team_execution_observer(Some(Arc::new(GlobalTeamExecutionObserver)));
}

fn workers_json(entries: &[(String, Value)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(agent_id, value)| json!({ "agentId": agent_id, "result": value }))
            .collect(),
    )
}

fn errors_json(entries: &[(String, Value)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(agent_id, error)| json!({ "agentId": agent_id, "error": error }))
            .collect(),
    )
}
