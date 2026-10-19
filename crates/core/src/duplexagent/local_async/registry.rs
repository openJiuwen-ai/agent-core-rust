use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};

use super::events::{AsyncToolEventSink, LocalAsyncToolEvent, LocalAsyncToolEventType};
use super::task::{
    AsyncToolCompletion, AsyncToolFailure, AsyncToolHandle, AsyncToolProgress,
    AsyncToolSnapshot, CancelReason, LocalAsyncToolStatus, StartAsyncToolRequest,
};

const DEFAULT_TTL_MS: i64 = 600_000;
/// How long a `(session, callId)` tombstone outlives a terminal task.
const DEFAULT_TOMBSTONE_MS: i64 = 600_000;
/// Upper bound on retained task records. Terminal records are evicted
/// oldest-first when the ledger is full; if every record is open, new starts
/// are rejected with `LAT_CAPACITY_EXCEEDED`.
pub const MAX_TASKS: usize = 4_096;

fn tombstone_key(session_id: &str, call_id: &str) -> (String, String) {
    (session_id.to_string(), call_id.to_string())
}

fn record_tombstone(state: &mut RegistryState, session_id: &str, call_id: &str, now: i64) {
    state.tombstones.insert(
        tombstone_key(session_id, call_id),
        now.saturating_add(DEFAULT_TOMBSTONE_MS),
    );
}

/// True when an unexpired tombstone blocks a repeated `callId`. Expired
/// entries are removed opportunistically.
fn is_tombstoned(state: &mut RegistryState, key: &(String, String), now: i64) -> bool {
    match state.tombstones.get(key).copied() {
        Some(expiry) if expiry > now => true,
        Some(_) => {
            state.tombstones.remove(key);
            false
        }
        None => false,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn error(message: impl Into<String>) -> BaseError {
    build_error(StatusCode::Error, message)
}

fn task_event(
    event_type: LocalAsyncToolEventType,
    task_id: String,
    session_id: String,
    merge_group_id: Option<String>,
    payload: Value,
) -> LocalAsyncToolEvent {
    LocalAsyncToolEvent {
        event_type,
        task_id: Some(task_id),
        session_id,
        merge_group_id,
        window_id: None,
        leader_call_id: None,
        payload,
        ts_ms: now_ms(),
    }
}

/// Snapshot of a task at completion time, used to feed the merge window.
#[derive(Debug, Clone)]
pub struct CompletionInfo {
    pub task_id: String,
    pub session_id: String,
    pub call_id: String,
    pub tool_name: String,
    pub user_query: Option<String>,
    pub ua_turn_seq: Option<i64>,
    pub merge_group_id: Option<String>,
    pub status: LocalAsyncToolStatus,
    pub result: Option<Value>,
}

#[derive(Debug, Clone)]
struct TaskRecord {    task_id: String,
    session_id: String,
    call_id: String,
    tool_name: String,
    user_query: Option<String>,
    ua_turn_seq: Option<i64>,
    merge_group_id: Option<String>,
    deadline_ms: Option<u64>,
    deadline_at_ms: Option<i64>,
    status: LocalAsyncToolStatus,
    result: Option<Value>,
    started_at_ms: i64,
    updated_at_ms: i64,
    order: u64,
}

impl TaskRecord {
    fn completion_info(&self) -> CompletionInfo {
        CompletionInfo {
            task_id: self.task_id.clone(),
            session_id: self.session_id.clone(),
            call_id: self.call_id.clone(),
            tool_name: self.tool_name.clone(),
            user_query: self.user_query.clone(),
            ua_turn_seq: self.ua_turn_seq,
            merge_group_id: self.merge_group_id.clone(),
            status: self.status,
            result: self.result.clone(),
        }
    }

    fn to_snapshot(&self) -> AsyncToolSnapshot {        AsyncToolSnapshot {
            task_id: self.task_id.clone(),
            call_id: self.call_id.clone(),
            status: self.status,
            merge_group_id: self.merge_group_id.clone(),
            started_at_ms: self.started_at_ms,
            deadline_ms: self.deadline_ms,
        }
    }

    fn is_terminal(&self) -> bool {
        self.status.is_terminal()
    }
}

struct RegistryState {
    tasks: HashMap<String, TaskRecord>,
    call_index: HashMap<(String, String), String>,
    /// `(sessionId, callId) -> expiry_ms`. Keeps duplicate submissions rejected
    /// after the terminal task record itself is swept.
    tombstones: HashMap<(String, String), i64>,
    released_sessions: HashSet<String>,
    next_task_id: u64,
    next_order: u64,
}

/// Per-session ledger for local async tool tasks.
pub struct LocalAsyncToolRegistry {
    state: Mutex<RegistryState>,
    /// Event sink installed by the JNI/Java bridge. Events are always published
    /// after the ledger lock is released (see `publish`).
    event_sink: RwLock<Option<Arc<dyn AsyncToolEventSink>>>,
}

impl LocalAsyncToolRegistry {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(RegistryState {
                tasks: HashMap::new(),
                call_index: HashMap::new(),
                tombstones: HashMap::new(),
                released_sessions: HashSet::new(),
                next_task_id: 0,
                next_order: 0,
            }),
            event_sink: RwLock::new(None),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, RegistryState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Install (or clear, with `None`) the event sink.
    pub fn set_event_sink(&self, sink: Option<Arc<dyn AsyncToolEventSink>>) {
        let mut guard = self
            .event_sink
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = sink;
    }

    /// Publish an event. Callers must have dropped the ledger guard first.
    fn publish(&self, event: LocalAsyncToolEvent) {
        let sink = self
            .event_sink
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(sink) = sink {
            sink.publish(event);
        }
    }

    pub fn start(&self, request: StartAsyncToolRequest) -> Result<AsyncToolHandle, BaseError> {
        if request.session_id.trim().is_empty()
            || request.call_id.trim().is_empty()
            || request.tool_name.trim().is_empty()
        {
            return Err(error("LAT_INVALID_REQUEST: sessionId/callId/toolName are required"));
        }

        let mut state = self.lock();
        if state.released_sessions.contains(&request.session_id) {
            return Err(error("LAT_SESSION_RELEASED"));
        }
        let call_key = (request.session_id.clone(), request.call_id.clone());
        let now = now_ms();
        if state.call_index.contains_key(&call_key) || is_tombstoned(&mut state, &call_key, now)
        {
            return Err(error("LAT_DUPLICATE_CALL_ID"));
        }

        if state.tasks.len() >= MAX_TASKS {
            let evict = state
                .tasks
                .values()
                .filter(|task| task.is_terminal())
                .min_by_key(|task| (task.updated_at_ms, task.order))
                .map(|task| task.task_id.clone());
            match evict {
                Some(task_id) => {
                    if let Some(task) = state.tasks.remove(&task_id) {
                        state
                            .call_index
                            .remove(&(task.session_id.clone(), task.call_id.clone()));
                        record_tombstone(
                            &mut state,
                            &task.session_id,
                            &task.call_id,
                            now,
                        );
                    }
                }
                None => return Err(error("LAT_CAPACITY_EXCEEDED")),
            }
        }

        state.next_task_id += 1;
        state.next_order += 1;
        let task_id = format!("lat_{}", state.next_task_id);
        let started_at_ms = now;
        let deadline_at_ms = request
            .deadline_ms
            .map(|deadline| started_at_ms.saturating_add(deadline as i64));
        let record = TaskRecord {
            task_id: task_id.clone(),
            session_id: request.session_id,
            call_id: request.call_id,
            tool_name: request.tool_name,
            user_query: request.user_query,
            ua_turn_seq: request.ua_turn_seq,
            merge_group_id: request.merge_group_id,
            deadline_ms: request.deadline_ms,
            deadline_at_ms,
            status: LocalAsyncToolStatus::Started,
            result: None,
            started_at_ms,
            updated_at_ms: started_at_ms,
            order: state.next_order,
        };
        state.call_index.insert(call_key, task_id.clone());
        state.tasks.insert(task_id.clone(), record);

        Ok(AsyncToolHandle {
            task_id,
            status: LocalAsyncToolStatus::Started,
        })
    }

    pub fn mark_running(&self, task_id: &str) -> Result<(), BaseError> {
        let mut state = self.lock();
        let task = state
            .tasks
            .get_mut(task_id)
            .ok_or_else(|| error("LAT_NOT_FOUND"))?;
        match task.status {
            LocalAsyncToolStatus::Started => {
                task.status = LocalAsyncToolStatus::Running;
                task.updated_at_ms = now_ms();
                Ok(())
            }
            LocalAsyncToolStatus::Running => Ok(()),
            _ => Err(error("LAT_ALREADY_TERMINAL")),
        }
    }

    pub fn progress(&self, progress: AsyncToolProgress) -> Result<(), BaseError> {
        let mut state = self.lock();
        let task = state
            .tasks
            .get_mut(&progress.task_id)
            .ok_or_else(|| error("LAT_NOT_FOUND"))?;
        if task.is_terminal() {
            return Err(error("LAT_ALREADY_TERMINAL"));
        }
        task.updated_at_ms = now_ms();
        let session_id = task.session_id.clone();
        let merge_group_id = task.merge_group_id.clone();
        drop(state);

        self.publish(task_event(
            LocalAsyncToolEventType::Progress,
            progress.task_id,
            session_id,
            merge_group_id,
            json!({
                "stage": progress.stage,
                "message": progress.message,
                "payload": progress.payload,
                "seq": progress.seq,
            }),
        ));
        Ok(())
    }

    pub fn complete(&self, completion: AsyncToolCompletion) -> Result<(), BaseError> {
        let mut state = self.lock();
        let task = state
            .tasks
            .get_mut(&completion.task_id)
            .ok_or_else(|| error("LAT_NOT_FOUND"))?;
        let event_type = match task.status {
            LocalAsyncToolStatus::Started | LocalAsyncToolStatus::Running => {
                task.status = LocalAsyncToolStatus::Completed;
                task.result = Some(completion.result.clone());
                LocalAsyncToolEventType::Completed
            }
            LocalAsyncToolStatus::Cancelled => {
                task.status = LocalAsyncToolStatus::Late;
                task.result = Some(completion.result.clone());
                LocalAsyncToolEventType::Late
            }
            _ => return Err(error("LAT_ALREADY_TERMINAL")),
        };
        let now = now_ms();
        task.updated_at_ms = now;
        let session_id = task.session_id.clone();
        let call_id = task.call_id.clone();
        let merge_group_id = task.merge_group_id.clone();
        record_tombstone(&mut state, &session_id, &call_id, now);
        drop(state);

        self.publish(task_event(
            event_type,
            completion.task_id,
            session_id,
            merge_group_id,
            json!({
                "result": completion.result,
                "resultType": completion.result_type,
                "metadata": completion.metadata,
            }),
        ));
        Ok(())
    }

    pub fn fail(&self, failure: AsyncToolFailure) -> Result<(), BaseError> {
        let mut state = self.lock();
        let task = state
            .tasks
            .get_mut(&failure.task_id)
            .ok_or_else(|| error("LAT_NOT_FOUND"))?;
        let event_type = match task.status {
            LocalAsyncToolStatus::Started | LocalAsyncToolStatus::Running => {
                task.status = LocalAsyncToolStatus::Failed;
                LocalAsyncToolEventType::Failed
            }
            LocalAsyncToolStatus::Cancelled => {
                task.status = LocalAsyncToolStatus::Late;
                LocalAsyncToolEventType::Late
            }
            _ => return Err(error("LAT_ALREADY_TERMINAL")),
        };
        let now = now_ms();
        task.updated_at_ms = now;
        let session_id = task.session_id.clone();
        let call_id = task.call_id.clone();
        let merge_group_id = task.merge_group_id.clone();
        record_tombstone(&mut state, &session_id, &call_id, now);
        drop(state);

        self.publish(task_event(
            event_type,
            failure.task_id,
            session_id,
            merge_group_id,
            json!({
                "code": failure.code,
                "message": failure.message,
                "retryable": failure.retryable,
            }),
        ));
        Ok(())
    }

    pub fn cancel(&self, task_id: &str, reason: CancelReason) -> Result<bool, BaseError> {
        let mut state = self.lock();
        let task = state
            .tasks
            .get_mut(task_id)
            .ok_or_else(|| error("LAT_NOT_FOUND"))?;
        match task.status {
            LocalAsyncToolStatus::Started | LocalAsyncToolStatus::Running => {
                let now = now_ms();
                task.status = LocalAsyncToolStatus::Cancelled;
                task.updated_at_ms = now;
                let session_id = task.session_id.clone();
                let call_id = task.call_id.clone();
                let merge_group_id = task.merge_group_id.clone();
                let task_id = task.task_id.clone();
                record_tombstone(&mut state, &session_id, &call_id, now);
                drop(state);
                self.publish(task_event(
                    LocalAsyncToolEventType::Cancelled,
                    task_id,
                    session_id,
                    merge_group_id,
                    json!({ "reason": format!("{reason:?}") }),
                ));
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Cancel by the model-facing `callId` within a session.
    pub fn cancel_by_call_id(
        &self,
        session_id: &str,
        call_id: &str,
        reason: CancelReason,
    ) -> Result<bool, BaseError> {
        let task_id = {
            let state = self.lock();
            state
                .call_index
                .get(&tombstone_key(session_id, call_id))
                .cloned()
        };
        match task_id {
            Some(task_id) => self.cancel(&task_id, reason),
            None => Ok(false),
        }
    }

    pub fn cancel_by_session(
        &self,
        session_id: &str,
        reason: CancelReason,
    ) -> Result<usize, BaseError> {
        let mut state = self.lock();
        let mut cancelled = Vec::new();
        let now = now_ms();
        for task in state.tasks.values_mut() {
            if task.session_id == session_id
                && matches!(
                    task.status,
                    LocalAsyncToolStatus::Started | LocalAsyncToolStatus::Running
                )
            {
                task.status = LocalAsyncToolStatus::Cancelled;
                task.updated_at_ms = now;
                cancelled.push((
                    task.task_id.clone(),
                    task.session_id.clone(),
                    task.call_id.clone(),
                    task.merge_group_id.clone(),
                ));
            }
        }
        for (_, session, call_id, _) in &cancelled {
            record_tombstone(&mut state, session, call_id, now);
        }
        drop(state);

        let count = cancelled.len();
        for (task_id, session, _call_id, group) in cancelled {
            self.publish(task_event(
                LocalAsyncToolEventType::Cancelled,
                task_id,
                session,
                group,
                json!({ "reason": format!("{reason:?}"), "scope": "session" }),
            ));
        }
        Ok(count)
    }

    pub fn cancel_by_group(
        &self,
        session_id: &str,
        group_id: &str,
        reason: CancelReason,
    ) -> Result<usize, BaseError> {
        let mut state = self.lock();
        let mut cancelled = Vec::new();
        let now = now_ms();
        for task in state.tasks.values_mut() {
            if task.session_id == session_id
                && task.merge_group_id.as_deref() == Some(group_id)
                && matches!(
                    task.status,
                    LocalAsyncToolStatus::Started | LocalAsyncToolStatus::Running
                )
            {
                task.status = LocalAsyncToolStatus::Cancelled;
                task.updated_at_ms = now;
                cancelled.push((
                    task.task_id.clone(),
                    task.session_id.clone(),
                    task.call_id.clone(),
                    task.merge_group_id.clone(),
                ));
            }
        }
        for (_, session, call_id, _) in &cancelled {
            record_tombstone(&mut state, session, call_id, now);
        }
        drop(state);

        let count = cancelled.len();
        for (task_id, session, _call_id, group) in cancelled {
            self.publish(task_event(
                LocalAsyncToolEventType::Cancelled,
                task_id,
                session,
                group,
                json!({ "reason": format!("{reason:?}"), "scope": "group" }),
            ));
        }
        Ok(count)
    }

    pub fn is_cancelled(&self, task_id: &str) -> bool {
        self.lock()
            .tasks
            .get(task_id)
            .map(|task| task.status == LocalAsyncToolStatus::Cancelled)
            .unwrap_or(false)
    }

    pub fn status(&self, task_id: &str) -> Option<LocalAsyncToolStatus> {
        self.lock().tasks.get(task_id).map(|task| task.status)
    }

    pub fn result(&self, task_id: &str) -> Option<Value> {
        self.lock()
            .tasks
            .get(task_id)
            .and_then(|task| task.result.clone())
    }

    /// Metadata needed to feed a completed task into the merge window.
    pub fn completion_info(&self, task_id: &str) -> Option<CompletionInfo> {
        self.lock()
            .tasks
            .get(task_id)
            .map(TaskRecord::completion_info)
    }

    /// Same as [`Self::completion_info`] but resolved through `(session, callId)`.
    pub fn completion_info_by_call_id(
        &self,
        session_id: &str,
        call_id: &str,
    ) -> Option<CompletionInfo> {
        let state = self.lock();
        let task_id = state
            .call_index
            .get(&tombstone_key(session_id, call_id))?;
        state.tasks.get(task_id).map(TaskRecord::completion_info)
    }

    /// Publish an event from the service layer (merge windows, late results).
    pub fn publish_event(&self, event: LocalAsyncToolEvent) {
        self.publish(event);
    }

    /// First task (by creation order) in a merge group; used to carry
    /// toolName/userQuery into merged-window events.
    pub fn first_group_task_info(
        &self,
        session_id: &str,
        group_id: &str,
    ) -> Option<CompletionInfo> {
        let state = self.lock();
        state
            .tasks
            .values()
            .filter(|task| {
                task.session_id == session_id
                    && task.merge_group_id.as_deref() == Some(group_id)
            })
            .min_by_key(|task| task.order)
            .map(TaskRecord::completion_info)
    }

    /// Call ids belonging to a merge group, in creation order. Cancelled and
    /// abandoned tasks are excluded from the expected set.
    pub fn merge_group_call_ids(&self, session_id: &str, group_id: &str) -> Vec<String> {
        let state = self.lock();
        let mut rows: Vec<(u64, String)> = state
            .tasks
            .values()
            .filter(|task| {
                task.session_id == session_id
                    && task.merge_group_id.as_deref() == Some(group_id)
                    && !matches!(
                        task.status,
                        LocalAsyncToolStatus::Cancelled | LocalAsyncToolStatus::Abandoned
                    )
            })
            .map(|task| (task.order, task.call_id.clone()))
            .collect();
        rows.sort_by_key(|(order, _)| *order);
        rows.into_iter().map(|(_, call_id)| call_id).collect()
    }

    pub fn list_open(&self, session_id: &str) -> Vec<AsyncToolSnapshot> {
        let state = self.lock();
        let mut open: Vec<&TaskRecord> = state
            .tasks
            .values()
            .filter(|task| {
                task.session_id == session_id
                    && matches!(
                        task.status,
                        LocalAsyncToolStatus::Started | LocalAsyncToolStatus::Running
                    )
            })
            .collect();
        open.sort_by_key(|task| task.order);
        open.into_iter().map(TaskRecord::to_snapshot).collect()
    }

    pub fn release_session(&self, session_id: &str) -> Result<(), BaseError> {
        let mut state = self.lock();
        state.released_sessions.insert(session_id.to_string());
        let now = now_ms();
        for task in state.tasks.values_mut() {
            if task.session_id == session_id && !task.is_terminal() {
                task.status = LocalAsyncToolStatus::Abandoned;
                task.updated_at_ms = now;
            }
        }
        // P3.7: release is terminal for the session — drop duplicate-submission
        // state and the call index. Task records stay until TTL so status
        // queries still observe ABANDONED.
        state
            .tombstones
            .retain(|(session, _), _| session != session_id);
        state
            .call_index
            .retain(|(session, _), _| session != session_id);
        Ok(())
    }

    pub fn sweep(&self, now_ms: i64) -> usize {
        let mut state = self.lock();
        let mut changed = 0;
        let mut timed_out = Vec::new();
        for task in state.tasks.values_mut() {
            if !task.is_terminal()
                && task
                    .deadline_at_ms
                    .map(|deadline| deadline <= now_ms)
                    .unwrap_or(false)
            {
                task.status = LocalAsyncToolStatus::Failed;
                task.updated_at_ms = now_ms;
                changed += 1;
                timed_out.push((
                    task.task_id.clone(),
                    task.session_id.clone(),
                    task.call_id.clone(),
                    task.merge_group_id.clone(),
                ));
            }
        }
        for (_, session, call_id, _) in &timed_out {
            record_tombstone(&mut state, session, call_id, now_ms);
        }

        let expired: Vec<String> = state
            .tasks
            .values()
            .filter(|task| {
                task.is_terminal()
                    && task.updated_at_ms.saturating_add(DEFAULT_TTL_MS) <= now_ms
            })
            .map(|task| task.task_id.clone())
            .collect();
        for task_id in expired {
            if let Some(task) = state.tasks.remove(&task_id) {
                state
                    .call_index
                    .remove(&(task.session_id.clone(), task.call_id.clone()));
                // Refresh at removal time so duplicate protection outlives the
                // task record itself.
                record_tombstone(&mut state, &task.session_id, &task.call_id, now_ms);
                changed += 1;
            }
        }
        state.tombstones.retain(|_, expiry| *expiry > now_ms);
        drop(state);

        for (task_id, session, _call_id, group) in timed_out {
            self.publish(task_event(
                LocalAsyncToolEventType::Failed,
                task_id,
                session,
                group,
                json!({
                    "code": "LAT_TIMEOUT",
                    "message": "task deadline exceeded",
                    "retryable": false,
                }),
            ));
        }
        changed
    }
}

impl Default for LocalAsyncToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}
