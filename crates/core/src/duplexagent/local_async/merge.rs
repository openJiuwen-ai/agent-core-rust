use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};

/// Merge window state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeWindowStatus {
    Open,
    Wait,
    Merged,
    TimedOut,
    Single,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeDecisionAction {
    Merge,
    Wait,
    SettlePartial,
    Single,
}

#[derive(Debug, Clone)]
pub struct MergeSettings {
    pub wait_ms: u64,
    pub extend_ms: u64,
    pub max_results: usize,
    /// Closed windows are retained this long for snapshot/late diagnostics.
    pub window_ttl_ms: u64,
}

impl Default for MergeSettings {
    fn default() -> Self {
        Self {
            wait_ms: 4_000,
            extend_ms: 0,
            max_results: 16,
            window_ttl_ms: 600_000,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MergeArrival {
    pub call_id: String,
    pub task_id: String,
    pub group_id: String,
    pub result: Value,
    pub ua_turn_seq: Option<i64>,
    pub background: bool,
    pub cancelled: bool,
    pub working_control: bool,
    /// Lifted from the task record when the service feeds a completion in.
    pub tool_name: Option<String>,
    pub user_query: Option<String>,
}

impl MergeArrival {
    pub fn new(
        call_id: impl Into<String>,
        task_id: impl Into<String>,
        group_id: impl Into<String>,
        result: Value,
    ) -> Self {
        Self {
            call_id: call_id.into(),
            task_id: task_id.into(),
            group_id: group_id.into(),
            result,
            ua_turn_seq: None,
            background: false,
            cancelled: false,
            working_control: false,
            tool_name: None,
            user_query: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MergeEmitPlan {
    pub window_id: String,
    pub leader_call_id: String,
    pub emit_call_ids: Vec<String>,
    /// Expected callIds that never arrived; their entries in `merged_result`
    /// carry a `{"status":"执行中"}` placeholder.
    pub pending_call_ids: Vec<String>,
    pub merged_result: Value,
    pub timed_out: bool,
}

#[derive(Debug, Clone)]
pub struct MergeDecision {
    pub action: MergeDecisionAction,
    pub emit: Option<MergeEmitPlan>,
    pub reason: String,
    /// Set when a result arrived after its window closed; the caller applies
    /// `LateResultPolicy`.
    pub late: Option<MergeArrival>,
}

#[derive(Debug, Clone)]
pub struct MergeWindowSnapshot {
    pub window_id: String,
    pub status: MergeWindowStatus,
    pub expected: Vec<String>,
    pub arrived: Vec<String>,
    pub leader_call_id: Option<String>,
}

/// Leader selection / merge-decision SPI. Implementations run under the
/// coordinator lock and must not block or call back into it.
pub trait MergePolicy: Send + Sync {
    fn select_leader(&self, arrivals: &[MergeArrival], emit_ids: &[String]) -> Option<String>;
    fn should_merge(&self, expected_len: usize, arrivals: &[MergeArrival]) -> bool;
}

/// Default leader rule: foreground over background, then highest `uaTurnSeq`,
/// then the latest arrival; `workingControl` results are excluded when possible.
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultMergePolicy;

impl MergePolicy for DefaultMergePolicy {
    fn select_leader(&self, arrivals: &[MergeArrival], emit_ids: &[String]) -> Option<String> {
        let mut candidates: Vec<(usize, &MergeArrival)> = arrivals
            .iter()
            .enumerate()
            .filter(|(_, arrival)| {
                emit_ids.contains(&arrival.call_id) && !arrival.working_control
            })
            .collect();
        if candidates.is_empty() {
            candidates = arrivals
                .iter()
                .enumerate()
                .filter(|(_, arrival)| emit_ids.contains(&arrival.call_id))
                .collect();
        }
        if candidates.is_empty() {
            return None;
        }

        let foreground: Vec<(usize, &MergeArrival)> = candidates
            .iter()
            .copied()
            .filter(|(_, arrival)| !arrival.background)
            .collect();
        let pool = if foreground.is_empty() {
            candidates
        } else {
            foreground
        };

        let mut best: Option<(i64, usize, &MergeArrival)> = None;
        for (index, arrival) in pool {
            let sequence = arrival.ua_turn_seq.unwrap_or(i64::MIN);
            let replace = match best {
                None => true,
                Some((best_seq, best_index, _)) => {
                    (sequence, index) >= (best_seq, best_index)
                }
            };
            if replace {
                best = Some((sequence, index, arrival));
            }
        }
        best.map(|(_, _, arrival)| arrival.call_id.clone())
    }

    fn should_merge(&self, expected_len: usize, _arrivals: &[MergeArrival]) -> bool {
        expected_len > 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LateResultPolicy {
    Drop,
    Background,
}

/// P4.8: decides what to do with a result that arrived after its window closed.
#[derive(Debug, Clone)]
pub struct LateResultReconciler {
    policy: LateResultPolicy,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LateResultDecision {
    Drop {
        call_id: String,
    },
    Background {
        call_id: String,
        payload: Value,
    },
}

impl LateResultDecision {
    pub fn delivery(&self) -> &'static str {
        match self {
            Self::Drop { .. } => "drop",
            Self::Background { .. } => "background",
        }
    }
}

impl LateResultReconciler {
    pub fn new(policy: LateResultPolicy) -> Self {
        Self { policy }
    }

    pub fn policy(&self) -> LateResultPolicy {
        self.policy
    }

    pub fn reconcile(
        &self,
        arrival: &MergeArrival,
        window_id: Option<&str>,
    ) -> LateResultDecision {
        match self.policy {
            LateResultPolicy::Drop => LateResultDecision::Drop {
                call_id: arrival.call_id.clone(),
            },
            LateResultPolicy::Background => LateResultDecision::Background {
                call_id: arrival.call_id.clone(),
                payload: json!({
                    "callId": arrival.call_id,
                    "groupId": arrival.group_id,
                    "windowId": window_id,
                    "result": arrival.result,
                }),
            },
        }
    }
}

#[derive(Debug, Clone)]
struct WindowState {
    window_id: String,
    expected: Vec<String>,
    arrivals: Vec<MergeArrival>,
    arrival_ids: HashSet<String>,
    tombstones: HashSet<String>,
    status: MergeWindowStatus,
    leader: Option<String>,
    closed: bool,
    opened_at_ms: i64,
    closed_at_ms: Option<i64>,
}

impl WindowState {
    fn new(window_id: String, expected: Vec<String>) -> Self {
        Self {
            window_id,
            expected,
            arrivals: Vec::new(),
            arrival_ids: HashSet::new(),
            tombstones: HashSet::new(),
            status: MergeWindowStatus::Wait,
            leader: None,
            closed: false,
            opened_at_ms: now_ms(),
            closed_at_ms: None,
        }
    }

    fn emit_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        if self.expected.is_empty() {
            for arrival in &self.arrivals {
                if !ids.contains(&arrival.call_id) {
                    ids.push(arrival.call_id.clone());
                }
            }
            return ids;
        }
        for id in &self.expected {
            if self.arrival_ids.contains(id) {
                ids.push(id.clone());
            }
        }
        for arrival in &self.arrivals {
            if !ids.contains(&arrival.call_id) {
                ids.push(arrival.call_id.clone());
            }
        }
        ids
    }

    fn result_for(&self, call_id: &str) -> Value {
        self.arrivals
            .iter()
            .find(|arrival| arrival.call_id == call_id)
            .map(|arrival| arrival.result.clone())
            .unwrap_or(Value::Null)
    }

    fn pending(&self) -> Vec<String> {
        self.expected
            .iter()
            .filter(|id| !self.arrival_ids.contains(*id))
            .cloned()
            .collect()
    }

    fn build_plan(
        &self,
        timed_out: bool,
        partial: bool,
        policy: &dyn MergePolicy,
    ) -> Option<MergeEmitPlan> {
        let arrived_ids = self.emit_ids();
        let pending = if partial { self.pending() } else { Vec::new() };
        let leader = policy
            .select_leader(&self.arrivals, &arrived_ids)
            .or_else(|| pending.first().cloned())?;

        let mut merged = Vec::new();
        let emit_ids = if arrived_ids.is_empty() {
            pending.clone()
        } else {
            let mut ordered = arrived_ids;
            ordered.retain(|id| id != &leader);
            ordered.push(leader.clone());
            for id in &ordered {
                merged.push(json!({
                    "callId": id,
                    "result": self.result_for(id),
                }));
            }
            ordered
        };
        for id in &pending {
            merged.push(json!({
                "callId": id,
                "result": { "status": "执行中" },
                "pending": true,
            }));
        }

        Some(MergeEmitPlan {
            window_id: self.window_id.clone(),
            leader_call_id: leader,
            emit_call_ids: emit_ids,
            pending_call_ids: pending,
            merged_result: json!({ "merged": merged }),
            timed_out,
        })
    }

    fn tombstone_plan(&mut self, plan: &MergeEmitPlan) {
        for id in &plan.emit_call_ids {
            self.tombstones.insert(id.clone());
        }
        self.leader = Some(plan.leader_call_id.clone());
        self.closed = true;
        self.closed_at_ms = Some(now_ms());
    }
}

struct CoordinatorState {
    windows: HashMap<String, HashMap<String, WindowState>>,
}

/// Merge window coordinator.
pub struct MergeWindowCoordinator {
    settings: MergeSettings,
    policy: Arc<dyn MergePolicy>,
    state: Mutex<CoordinatorState>,
    next_window: AtomicU64,
}

impl MergeWindowCoordinator {
    pub fn new(settings: MergeSettings) -> Self {
        Self::with_policy(settings, Arc::new(DefaultMergePolicy))
    }

    pub fn with_policy(settings: MergeSettings, policy: Arc<dyn MergePolicy>) -> Self {
        Self {
            settings,
            policy,
            state: Mutex::new(CoordinatorState {
                windows: HashMap::new(),
            }),
            next_window: AtomicU64::new(0),
        }
    }

    pub fn settings(&self) -> &MergeSettings {
        &self.settings
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, CoordinatorState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn next_window_id(&self) -> String {
        format!("mw_{}", self.next_window.fetch_add(1, Ordering::SeqCst) + 1)
    }

    /// Register the expected call ids for a group before the first arrival.
    /// Production derives this from the in-flight ledger; tests use it to make
    /// the expected set explicit and deterministic.
    pub async fn open_expected(
        &self,
        session_id: &str,
        group_id: &str,
        expected: Vec<String>,
    ) -> Result<(), BaseError> {
        if session_id.trim().is_empty() || group_id.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "LAT_INVALID_REQUEST: sessionId/groupId are required",
            ));
        }
        let deduped = dedupe(expected);
        let window = WindowState::new(self.next_window_id(), deduped);
        let mut state = self.lock();
        state
            .windows
            .entry(session_id.to_string())
            .or_default()
            .insert(group_id.to_string(), window);
        Ok(())
    }

    /// Open the window only if the group has no window yet.
    pub async fn ensure_expected(
        &self,
        session_id: &str,
        group_id: &str,
        expected: Vec<String>,
    ) -> Result<(), BaseError> {
        if session_id.trim().is_empty() || group_id.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "LAT_INVALID_REQUEST: sessionId/groupId are required",
            ));
        }
        let deduped = dedupe(expected);
        let mut state = self.lock();
        let session = state
            .windows
            .entry(session_id.to_string())
            .or_default();
        if !session.contains_key(group_id) {
            session.insert(
                group_id.to_string(),
                WindowState::new(self.next_window_id(), deduped),
            );
        }
        Ok(())
    }

    /// Add a task that started while its window is still open/waiting.
    pub async fn add_expected(&self, session_id: &str, group_id: &str, call_id: &str) {
        if call_id.trim().is_empty() {
            return;
        }
        let mut state = self.lock();
        let Some(window) = state
            .windows
            .get_mut(session_id)
            .and_then(|groups| groups.get_mut(group_id))
        else {
            return;
        };
        if window.closed
            || !matches!(
                window.status,
                MergeWindowStatus::Open | MergeWindowStatus::Wait
            )
            || window.expected.iter().any(|id| id == call_id)
        {
            return;
        }
        window.expected.push(call_id.to_string());
    }

    pub async fn on_arrival(
        &self,
        session_id: &str,
        group_id: &str,
        arrival: MergeArrival,
    ) -> Result<MergeDecision, BaseError> {
        if session_id.trim().is_empty()
            || group_id.trim().is_empty()
            || arrival.call_id.trim().is_empty()
        {
            return Err(build_error(
                StatusCode::Error,
                "LAT_INVALID_REQUEST: sessionId/groupId/callId are required",
            ));
        }

        let mut state = self.lock();
        let session = state
            .windows
            .entry(session_id.to_string())
            .or_default();
        if !session.contains_key(group_id) {
            let window = WindowState::new(
                self.next_window_id(),
                vec![arrival.call_id.clone()],
            );
            session.insert(group_id.to_string(), window);
        }
        let window = session
            .get_mut(group_id)
            .expect("window inserted above");

        if window.tombstones.contains(&arrival.call_id) {
            return Ok(MergeDecision {
                action: MergeDecisionAction::Single,
                emit: None,
                reason: "duplicate_arrival".to_string(),
                late: None,
            });
        }
        if window.closed
            || !matches!(
                window.status,
                MergeWindowStatus::Open | MergeWindowStatus::Wait
            )
        {
            return Ok(MergeDecision {
                action: MergeDecisionAction::Single,
                emit: None,
                reason: "window_closed".to_string(),
                late: Some(arrival),
            });
        }

        if arrival.cancelled {
            window.tombstones.insert(arrival.call_id.clone());
            window.expected.retain(|id| id != &arrival.call_id);
            return Ok(MergeDecision {
                action: MergeDecisionAction::Single,
                emit: None,
                reason: "arrival_cancelled".to_string(),
                late: None,
            });
        }

        if window.arrivals.len() >= self.settings.max_results {
            // Capacity guard: never grow the merged payload past max_results.
            // The overflow result is surfaced as late (policy: drop/background).
            window.tombstones.insert(arrival.call_id.clone());
            return Ok(MergeDecision {
                action: MergeDecisionAction::Single,
                emit: None,
                reason: "max_results_exceeded".to_string(),
                late: Some(arrival),
            });
        }

        if window.arrival_ids.contains(&arrival.call_id) {
            return Ok(MergeDecision {
                action: MergeDecisionAction::Wait,
                emit: None,
                reason: "duplicate_arrival".to_string(),
                late: None,
            });
        }

        window.arrival_ids.insert(arrival.call_id.clone());
        window.arrivals.push(arrival);

        let expected_total = window.expected.len();
        let arrived_expected = window
            .expected
            .iter()
            .filter(|id| window.arrival_ids.contains(*id))
            .count();

        let action = if expected_total == 0 {
            Some(MergeDecisionAction::Single)
        } else if arrived_expected == expected_total {
            Some(if self
                .policy
                .should_merge(expected_total, &window.arrivals)
            {
                MergeDecisionAction::Merge
            } else {
                MergeDecisionAction::Single
            })
        } else {
            None
        };

        let Some(action) = action else {
            return Ok(MergeDecision {
                action: MergeDecisionAction::Wait,
                emit: None,
                reason: "wait_for_peers".to_string(),
                late: None,
            });
        };

        let Some(plan) = window.build_plan(false, false, self.policy.as_ref()) else {
            return Ok(MergeDecision {
                action: MergeDecisionAction::Single,
                emit: None,
                reason: "no_emittable_arrival".to_string(),
                late: None,
            });
        };
        window.tombstone_plan(&plan);
        window.status = if action == MergeDecisionAction::Merge {
            MergeWindowStatus::Merged
        } else {
            MergeWindowStatus::Single
        };
        Ok(MergeDecision {
            action,
            emit: Some(plan),
            reason: if action == MergeDecisionAction::Merge {
                "all_arrived".to_string()
            } else {
                "single_result".to_string()
            },
            late: None,
        })
    }

    pub async fn on_timeout(
        &self,
        session_id: &str,
        group_id: &str,
    ) -> Result<MergeEmitPlan, BaseError> {
        let mut state = self.lock();
        let window = state
            .windows
            .get_mut(session_id)
            .and_then(|groups| groups.get_mut(group_id))
            .ok_or_else(|| build_error(StatusCode::Error, "LAT_NOT_FOUND"))?;
        if window.closed {
            return Err(build_error(StatusCode::Error, "LAT_WINDOW_CLOSED"));
        }
        let plan = window
            .build_plan(true, true, self.policy.as_ref())
            .ok_or_else(|| build_error(StatusCode::Error, "LAT_WINDOW_CLOSED"))?;
        window.status = MergeWindowStatus::TimedOut;
        window.tombstone_plan(&plan);
        Ok(plan)
    }

    /// Session ids/groups whose wait window has expired.
    pub async fn expired_windows(&self, now_ms: i64) -> Vec<(String, String)> {
        let state = self.lock();
        let mut expired = Vec::new();
        for (session_id, groups) in &state.windows {
            for (group_id, window) in groups {
                if window.closed
                    || !matches!(
                        window.status,
                        MergeWindowStatus::Open | MergeWindowStatus::Wait
                    )
                {
                    continue;
                }
                let deadline =
                    window.opened_at_ms.saturating_add(self.settings.wait_ms as i64);
                if deadline <= now_ms {
                    expired.push((session_id.clone(), group_id.clone()));
                }
            }
        }
        expired
    }

    /// Remove a cancelled member from the window. When the cancel shrinks the
    /// expected set down to the already-arrived results, an emit plan is
    /// returned immediately (one-speak without waiting for the timeout).
    /// Remove closed windows whose `window_ttl_ms` elapsed. Returns the number
    /// of removed windows.
    pub async fn sweep_closed_windows(&self, now_ms: i64) -> usize {
        let mut state = self.lock();
        let ttl = self.settings.window_ttl_ms as i64;
        let mut removed = 0;
        for groups in state.windows.values_mut() {
            let before = groups.len();
            groups.retain(|_, window| {
                let expired = window.closed
                    && window
                        .closed_at_ms
                        .map(|closed| closed.saturating_add(ttl) <= now_ms)
                        .unwrap_or(false);
                !expired
            });
            removed += before - groups.len();
        }
        state.windows.retain(|_, groups| !groups.is_empty());
        removed
    }

    pub async fn on_cancel(
        &self,
        session_id: &str,
        call_id: &str,
    ) -> Result<Option<MergeEmitPlan>, BaseError> {
        let mut state = self.lock();
        let Some(window) = state
            .windows
            .get_mut(session_id)
            .and_then(|groups| groups.values_mut().find(|window| {
                window.expected.iter().any(|id| id == call_id)
                    || window.arrival_ids.contains(call_id)
            }))
        else {
            return Ok(None);
        };
        window.expected.retain(|id| id != call_id);
        window.arrivals.retain(|arrival| arrival.call_id != call_id);
        window.arrival_ids.remove(call_id);
        window.tombstones.insert(call_id.to_string());

        if window.closed
            || !matches!(
                window.status,
                MergeWindowStatus::Open | MergeWindowStatus::Wait
            )
        {
            return Ok(None);
        }
        if window.expected.is_empty() {
            window.status = MergeWindowStatus::Closed;
            window.closed = true;
            window.closed_at_ms = Some(now_ms());
            return Ok(None);
        }
        let arrived = window
            .expected
            .iter()
            .filter(|id| window.arrival_ids.contains(*id))
            .count();
        if arrived != window.expected.len() {
            return Ok(None);
        }
        let Some(plan) = window.build_plan(false, false, self.policy.as_ref()) else {
            return Ok(None);
        };
        window.tombstone_plan(&plan);
        window.status = if plan.emit_call_ids.len() > 1 {
            MergeWindowStatus::Merged
        } else {
            MergeWindowStatus::Single
        };
        Ok(Some(plan))
    }

    pub async fn on_new_user_turn(
        &self,
        session_id: &str,
    ) -> Result<Option<MergeEmitPlan>, BaseError> {
        let mut state = self.lock();
        let Some(groups) = state.windows.get_mut(session_id) else {
            return Ok(None);
        };
        let mut last_plan = None;
        for window in groups.values_mut() {
            if window.closed {
                continue;
            }
            let plan = window.build_plan(false, true, self.policy.as_ref());
            window.status = MergeWindowStatus::Closed;
            window.closed = true;
            window.closed_at_ms = Some(now_ms());
            if let Some(plan) = plan {
                window.tombstone_plan(&plan);
                last_plan = Some(plan);
            }
        }
        Ok(last_plan)
    }

    pub async fn on_session_release(&self, session_id: &str) -> Result<(), BaseError> {
        let mut state = self.lock();
        state.windows.remove(session_id);
        Ok(())
    }

    pub async fn snapshot(&self, session_id: &str) -> Option<MergeWindowSnapshot> {
        let state = self.lock();
        let window = state.windows.get(session_id)?.values().next()?;
        Some(MergeWindowSnapshot {
            window_id: window.window_id.clone(),
            status: window.status,
            expected: window.expected.clone(),
            arrived: window
                .arrivals
                .iter()
                .map(|arrival| arrival.call_id.clone())
                .collect(),
            leader_call_id: window.leader.clone(),
        })
    }
}

impl Default for MergeWindowCoordinator {
    fn default() -> Self {
        Self::new(MergeSettings::default())
    }
}

fn dedupe(expected: Vec<String>) -> Vec<String> {
    let mut deduped = Vec::new();
    for id in expected {
        if !id.trim().is_empty() && !deduped.contains(&id) {
            deduped.push(id);
        }
    }
    deduped
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
