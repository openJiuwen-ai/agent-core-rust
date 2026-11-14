//! 前台 ReAct 模型调用边界的工具结果合并窗口；不依赖 runner 调度层。
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

/// One tool result that returned while a foreground merge window was open.
#[derive(Debug, Clone)]
pub(crate) struct MergeWindowReturned {
    pub call_id: String,
    pub tool_name: String,
    pub output: String,
}

#[derive(Default)]
struct MergeWindowState {
    /// The successor turn that owns this window. Only that turn can close it;
    /// the superseded turn's own completion must not drain it.
    owner_turn_id: String,
    timeout_ms: Option<u64>,
    /// call_id -> tool_name for calls still in flight when the window opened.
    pending: HashMap<String, String>,
    returned: Vec<MergeWindowReturned>,
    notify: Option<Arc<tokio::sync::Notify>>,
}

fn merge_window_store() -> &'static Mutex<HashMap<String, MergeWindowState>> {
    static STORE: OnceLock<Mutex<HashMap<String, MergeWindowState>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Calls whose merge window already closed without a result. A result arriving
/// later must take the `U*` background-round path, not the successor's merge
/// rail.
fn late_window_calls() -> &'static Mutex<HashMap<String, HashSet<String>>> {
    static STORE: OnceLock<Mutex<HashMap<String, HashSet<String>>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn merge_window_is_late(session_id: &str, call_id: &str) -> bool {
    late_window_calls()
        .lock()
        .expect("late window call store poisoned")
        .get(session_id)
        .map(|calls| calls.contains(call_id))
        .unwrap_or(false)
}

/// Drop all merge-window state for a session (session teardown).
pub(crate) fn merge_window_clear_session(session_id: &str) {
    routed_calls()
        .lock()
        .expect("routed calls poisoned")
        .remove(session_id);
    merge_window_store()
        .lock()
        .expect("merge window store poisoned")
        .remove(session_id);
    late_window_calls()
        .lock()
        .expect("late window call store poisoned")
        .remove(session_id);
}

fn merge_window_notify(session_id: &str) -> Arc<tokio::sync::Notify> {
    let mut store = merge_window_store()
        .lock()
        .expect("merge window store poisoned");
    let state = store.entry(session_id.to_string()).or_default();
    state
        .notify
        .get_or_insert_with(|| Arc::new(tokio::sync::Notify::new()))
        .clone()
}

/// Open/extend the merge window when a newer turn supersedes the current one.
/// `pending` are calls that were closed with synthetic placeholders; `returned`
/// are real results already parked at supersede time.
pub(crate) fn merge_window_record_supersede(
    session_id: &str,
    owner_turn_id: &str,
    pending: impl IntoIterator<Item = (String, String)>,
    returned: impl IntoIterator<Item = MergeWindowReturned>,
) {
    let _ = merge_window_notify(session_id);
    let mut store = merge_window_store()
        .lock()
        .expect("merge window store poisoned");
    let state = store.entry(session_id.to_string()).or_default();
    state.owner_turn_id = owner_turn_id.to_string();
    if state.notify.is_none() {
        state.notify = Some(Arc::new(tokio::sync::Notify::new()));
    }
    for (call_id, tool_name) in pending {
        if !call_id.trim().is_empty() && !state.returned.iter().any(|r| r.call_id == call_id) {
            state.pending.insert(call_id, tool_name);
        }
    }
    for result in returned {
        state.pending.remove(&result.call_id);
        if !state
            .returned
            .iter()
            .any(|existing| existing.call_id == result.call_id)
        {
            state.returned.push(result);
        }
    }
    log::info!(
        "[duplex-turn] merge window open session={} owner={} pending={} returned={}",
        session_id,
        state.owner_turn_id,
        state.pending.len(),
        state.returned.len()
    );
}

/// Record a real tool result that returned while the window is open. No-op
/// after the window closed (the late result takes the background `U*` path).
#[cfg(test)]
pub(crate) fn merge_window_mark_returned(
    session_id: &str,
    call_id: &str,
    tool_name: &str,
    output: &str,
) {
    if call_id.trim().is_empty() {
        return;
    }
    let notify = {
        let mut store = merge_window_store()
            .lock()
            .expect("merge window store poisoned");
        let Some(state) = store.get_mut(session_id) else {
            return;
        };
        state.pending.remove(call_id);
        if !state
            .returned
            .iter()
            .any(|existing| existing.call_id == call_id)
        {
            state.returned.push(MergeWindowReturned {
                call_id: call_id.to_string(),
                tool_name: tool_name.to_string(),
                output: output.to_string(),
            });
        }
        state.notify.clone()
    };
    if let Some(notify) = notify {
        notify.notify_one();
    }
}

/// Close the window: wait until the deadline or until every pending call has
/// returned (whichever comes first), then drain returned + still-pending
/// calls. An unknown session returns immediately.
pub(crate) async fn merge_window_close(
    session_id: &str,
    turn_id: &str,
    timeout_ms: u64,
) -> (Vec<MergeWindowReturned>, Vec<(String, String)>) {
    let notify = {
        let store = merge_window_store()
            .lock()
            .expect("merge window store poisoned");
        let Some(state) = store.get(session_id) else {
            log::info!(
                "[duplex-turn] merge window close session={} turn={} (no window)",
                session_id,
                turn_id
            );
            return (Vec::new(), Vec::new());
        };
        if state.owner_turn_id != turn_id {
            log::info!(
                "[duplex-turn] merge window close skipped session={} owner={} turn={}",
                session_id,
                state.owner_turn_id,
                turn_id
            );
            return (Vec::new(), Vec::new());
        }
        if state.pending.is_empty() {
            drop(store);
            log::info!(
                "[duplex-turn] merge window close session={} (all returned)",
                session_id
            );
            return merge_window_drain(session_id, turn_id);
        }
        state.notify.clone()
    };
    log::info!(
        "[duplex-turn] merge window close session={} timeout_ms={}",
        session_id,
        timeout_ms
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    loop {
        {
            let store = merge_window_store()
                .lock()
                .expect("merge window store poisoned");
            match store.get(session_id) {
                None => return (Vec::new(), Vec::new()),
                Some(state) if state.owner_turn_id != turn_id => {
                    // A newer successor took over the window.
                    return (Vec::new(), Vec::new());
                }
                Some(state) if state.pending.is_empty() => {
                    drop(store);
                    return merge_window_drain(session_id, turn_id);
                }
                Some(_) => {}
            }
        }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return merge_window_drain(session_id, turn_id);
        }
        match &notify {
            Some(notify) => {
                tokio::select! {
                    _ = notify.notified() => {}
                    _ = tokio::time::sleep(remaining) => return merge_window_drain(session_id, turn_id),
                }
            }
            None => tokio::time::sleep(remaining).await,
        }
    }
}

fn merge_window_drain(
    session_id: &str,
    turn_id: &str,
) -> (Vec<MergeWindowReturned>, Vec<(String, String)>) {
    let mut store = merge_window_store()
        .lock()
        .expect("merge window store poisoned");
    if store
        .get(session_id)
        .is_none_or(|state| state.owner_turn_id != turn_id)
    {
        return (Vec::new(), Vec::new());
    }
    let Some(state) = store.remove(session_id) else {
        return (Vec::new(), Vec::new());
    };
    let returned = state.returned;
    let pending: Vec<(String, String)> = state.pending.into_iter().collect();
    // 在同一把窗口锁内标记迟到，防止关窗与单工具回传之间出现空隙。
    log::info!(
        "[duplex-turn] merge window drain session={} returned={} pending={}",
        session_id,
        returned.len(),
        pending.len()
    );
    // Calls that never returned keep their window closed: a later result goes
    // to a fresh `U*` background round instead of the successor's merge rail.
    if !pending.is_empty() {
        let mut late = late_window_calls()
            .lock()
            .expect("late window call store poisoned");
        let calls = late.entry(session_id.to_string()).or_default();
        for (call_id, _) in &pending {
            calls.insert(call_id.clone());
        }
    }
    drop(store);
    (returned, pending)
}

/// 首个 A 晚于接管信号时，将这批调用补入已经存在的后继窗口。
pub(crate) fn register_planned(
    session_id: &str,
    source_turn_id: &str,
    calls: &[crate::models::tool_call::ToolCall],
) {
    let mut store = merge_window_store()
        .lock()
        .expect("merge window store poisoned");
    let Some(state) = store.get_mut(session_id) else {
        return;
    };
    if state.owner_turn_id == source_turn_id {
        return;
    }
    for call in calls {
        if let Some(id) = call.id.as_deref().filter(|id| !id.is_empty()) {
            if !state.returned.iter().any(|r| r.call_id == id) {
                state.pending.insert(id.to_string(), call.name.clone());
            }
        }
    }
}

/// 设置后继窗口的等待时长；计时从工具执行后的模型调用边界开始。
pub(crate) fn set_timeout(session_id: &str, timeout_ms: u64) {
    if let Some(state) = merge_window_store()
        .lock()
        .expect("merge window store poisoned")
        .get_mut(session_id)
    {
        state.timeout_ms = Some(timeout_ms);
    }
}

/// 仅窗口所属轮次在第二次及之后的模型调用前等待。
pub(crate) async fn close_before_model(
    session_id: &str,
    turn_id: &str,
) -> (Vec<MergeWindowReturned>, Vec<(String, String)>) {
    let timeout_ms = {
        let store = merge_window_store()
            .lock()
            .expect("merge window store poisoned");
        let Some(state) = store.get(session_id).filter(|s| s.owner_turn_id == turn_id) else {
            return (Vec::new(), Vec::new());
        };
        state.timeout_ms.unwrap_or(2_000)
    };
    merge_window_close(session_id, turn_id, timeout_ms).await
}

fn routed_calls() -> &'static Mutex<HashMap<String, HashSet<String>>> {
    static ROUTED: OnceLock<Mutex<HashMap<String, HashSet<String>>>> = OnceLock::new();
    ROUTED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 单项完成和旧轮整批退出可能重复交接，按会话及 callId 只交付一次。
pub(crate) fn claim_delivery(session_id: &str, call_id: &str) -> bool {
    routed_calls()
        .lock()
        .expect("routed calls poisoned")
        .entry(session_id.to_string())
        .or_default()
        .insert(call_id.to_string())
}

/// 获取窗口所属后继；后继尚未 Running 时也可以接收旧轮已完成的工具。
pub(crate) fn owner(session_id: &str) -> Option<String> {
    merge_window_store()
        .lock()
        .expect("merge window store poisoned")
        .get(session_id)
        .map(|s| s.owner_turn_id.clone())
}

/// 与关窗共用一把锁：结果要么进入窗口，要么明确转交 U*，不会落在两者之间。
pub(crate) fn queue_for_merge(entry: super::late_tool_result_merge_rail::LateToolResult) -> bool {
    let mut store = merge_window_store()
        .lock()
        .expect("merge window store poisoned");
    if merge_window_is_late(&entry.session_id, &entry.call_id) {
        return false;
    }
    if let Some(state) = store.get_mut(&entry.session_id) {
        state.pending.remove(&entry.call_id);
        if !state.returned.iter().any(|r| r.call_id == entry.call_id) {
            state.returned.push(MergeWindowReturned {
                call_id: entry.call_id,
                tool_name: entry.tool_name,
                output: entry.output,
            });
        }
        if let Some(notify) = &state.notify {
            notify.notify_one();
        }
    } else {
        // 非窗口调用保持既有的 next-model-call 合并行为。
        super::late_tool_result_merge_rail::LateToolResultStore::put(entry);
    }
    true
}
