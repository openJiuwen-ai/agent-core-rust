//! React round context: per-task-scope state bound for the duration of a
//! ReAct round.
//!
//! Mirrors Java `ReactRoundContext` (static utility holding 7 `ThreadLocal`
//! fields). Tokio's work-stealing runtime makes `thread_local!` unsound across
//! `.await` points, so the 7 slots are ported as a single `task_local!`
//! holding a `RefCell<ReactRoundState>` (one task-local, one struct - cleaner
//! than 7 separate task-locals).
//!
//! The MCP async task progress slot holds a raw [`serde_json::Value`] until
//! the strong `McpAsyncTaskProgressPayload` type is sunk (Phase 5); the async
//! layer resolves it then.
//!
//! Java `resolveContextEngine(AgentCallbackContext)` is NOT ported: Java's
//! `extra` map stores arbitrary objects (a `ContextEngine` reference), but the
//! Rust `AgentCallbackContext.extra` is `HashMap<String, serde_json::Value>`
//! (JSON-able only). Rust react consumers pass the `ContextEngine` directly
//! instead of stashing it in the extra map. The `CONTEXT_ENGINE_EXTRA_KEY`
//! constant is retained for compatibility.

use std::cell::RefCell;
use std::sync::Arc;

use tokio::task_local;

use super::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::react::background_completion_async_event_emitter::BackgroundCompletionAsyncEventEmitter;
use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter;
use crate::session::agent_session::TaskScopedAgentSessionApi;

/// Extra-map key under which Java stashed the context engine.
pub const CONTEXT_ENGINE_EXTRA_KEY: &str = "_react_context_engine";

/// Extra key: rail-supplied assistant text that closes the current TA pair
/// without a second LLM call. Mirrors Java
/// `ReactRoundContext.FORCE_FINISH_TA_ASSISTANT`.
pub const FORCE_FINISH_TA_ASSISTANT: &str = "force_finish_ta_assistant";

/// Per-round state carried in the task-local. All slots optional (absent =
/// default).
#[derive(Default)]
struct ReactRoundState {
    task_id: Option<String>,
    stamp_round: Option<i32>,
    ua_turn_seq: Option<i32>,
    bg_completion: bool,
    /// Mirrors Java `CURRENT_MERGE_SHARED_SESSION_HISTORY` (per-round slot):
    /// true only for true background completion or MCP terminal
    /// `continue_react` rounds; speak-only progress rounds stay isolated.
    merge_shared_session_history: Option<bool>,
    progress_stage: Option<String>,
    progress_payload: Option<RemoteDelegationProgressPayload>,
    /// MCP async task progress payload (strong type, see
    /// `async_tasks/api/mcp_async_task_progress_payload.rs`).
    mcp_async_payload: Option<McpAsyncTaskProgressPayload>,
    /// Agent stream event emitter for the current round. Mirrors Java
    /// `AgentStreamEventEmitter` stashed in `ctx.extra` under
    /// `CONTEXT_KEY`; rust `ctx.extra` is JSON-only so the emitter lives here.
    /// Set by `register_stream_event_emitter`; read by
    /// `resolve_stream_event_emitter`. `Option<Arc<...>>` because the emitter
    /// is not `Clone` (AtomicBool/Mutex state) and must be shared by `Arc`.
    stream_event_emitter: Option<Arc<AgentStreamEventEmitter>>,
    /// Background completion async emitter for the current round. Mirrors Java
    /// `BackgroundCompletionAsyncEventEmitter` stashed in `ctx.extra` under
    /// `CONTEXT_KEY`; rust `ctx.extra` is JSON-only so the emitter lives here
    /// (same pattern as `stream_event_emitter`). Set by
    /// `register_stream_event_emitter` when the round is a background
    /// completion with `ASYNC_AGENT_EVENTS` delivery; read by
    /// `resolve_background_async_event_emitter`.
    background_async_event_emitter: Option<Arc<BackgroundCompletionAsyncEventEmitter>>,
    /// Task-scoped session for OUTPUT `writeStream` routing (Java polymorphic
    /// `TaskScopedAgentSessionApi.writeStream`). Bound by `ReActTaskExecutor`
    /// when `DuplexTaskScheduler` passes the TaskScoped session into
    /// `execute_ability`.
    task_scoped_session: Option<Arc<TaskScopedAgentSessionApi>>,
    /// Id of the in-flight chat-model invocation, so the framework
    /// `Before request chat model` log can carry the same `model_call_id` as
    /// `[LLM-INPUT]` / `[LLM-OUTPUT]`. Java keeps this in a separate
    /// `ModelCallIdContext` ThreadLocal; it lives here because the rust LLM
    /// call crosses `.await` points onto other worker threads.
    model_call_id: Option<String>,
    /// Serialized live transcript for the in-flight rail dispatch, so JNI rails
    /// get a non-null `ctx.getContext()`. Java passes the live `ModelContext`
    /// object into a per-invoke ctx; rust owns it behind `&mut` and cannot lend
    /// it over JNI, so the loop republishes a snapshot before each rail fire.
    rail_context_messages: Option<String>,
}

task_local! {
    static REACT_ROUND: RefCell<ReactRoundState>;
}

fn with_state<R>(f: impl FnOnce(&mut ReactRoundState) -> R) -> Option<R> {
    REACT_ROUND.try_with(|c| f(&mut *c.borrow_mut())).ok()
}

/// Bind a task scope for the duration of `future`. `task_id` is cleared when
/// blank; `stamp_round` is always reset - mirrors Java `bindTaskScope`.
///
/// On exit, drops any rail-writeback slots this round left behind. Those
/// channels are keyed by this task id (see
/// `single_agent::rail_writeback::scope_key`); a round that force-finishes
/// before draining them would otherwise leak an entry per task.
pub async fn bind_task_scope<R, F>(task_id: Option<String>, future: F) -> R
where
    F: std::future::Future<Output = R>,
{
    let task_id = task_id.filter(|s| !s.trim().is_empty());
    struct Cleanup(Option<String>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if let Some(id) = &self.0 {
                crate::single_agent::rail_writeback::clear_scope(id);
            }
        }
    }
    let _cleanup = Cleanup(task_id.clone());
    let state = ReactRoundState {
        task_id,
        ..Default::default()
    };
    REACT_ROUND.scope(RefCell::new(state), future).await
}

pub fn current_task_id() -> Option<String> {
    REACT_ROUND
        .try_with(|c| c.borrow().task_id.clone())
        .ok()
        .flatten()
}

/// Alias of [`current_task_id`] - mirrors Java `currentHostTaskId`.
pub fn current_host_task_id() -> Option<String> {
    current_task_id()
}

/// Current UA turn sequence, defaulting to 0 outside a bound scope - mirrors
/// Java `currentUaTurnSeq`.
pub fn current_ua_turn_seq() -> i32 {
    REACT_ROUND
        .try_with(|c| c.borrow().ua_turn_seq.unwrap_or(0))
        .ok()
        .unwrap_or(0)
}

/// Alias of [`current_ua_turn_seq`] - mirrors Java `currentHostUaTurnSeq`.
pub fn current_host_ua_turn_seq() -> i32 {
    current_ua_turn_seq()
}

pub fn stamp_round_or_null() -> Option<i32> {
    REACT_ROUND
        .try_with(|c| c.borrow().stamp_round)
        .ok()
        .flatten()
}

pub fn set_stamp_round(iteration: i32) {
    let _ = with_state(|s| s.stamp_round = Some(iteration));
}

pub fn clear_stamp_round() {
    let _ = with_state(|s| s.stamp_round = None);
}

/// Bind the UA turn sequence; cleared when `< 0` - mirrors Java `bindUaTurnSeq`.
pub fn bind_ua_turn_seq(ua_turn_seq: i32) {
    let _ = with_state(|s| {
        s.ua_turn_seq = if ua_turn_seq >= 0 {
            Some(ua_turn_seq)
        } else {
            None
        }
    });
}

/// Bind whether this round merges the shared FG session history - mirrors
/// Java `ReactRoundContext.bindMergeSharedSessionHistory`. Bound by the react
/// executor per round type (`true` for true background completion / MCP
/// terminal `continue_react`, `false` for speak-only progress rounds).
pub fn bind_merge_shared_session_history(enabled: bool) {
    let _ = with_state(|s| {
        s.merge_shared_session_history = Some(enabled);
    });
}

/// Whether this round merges shared FG history via `BackgroundHistoryRail` -
/// mirrors Java `shouldMergeSharedSessionHistory` (only `true` when explicitly
/// bound; unbound rounds default to isolated).
pub fn should_merge_shared_session_history() -> bool {
    REACT_ROUND
        .try_with(|c| c.borrow().merge_shared_session_history == Some(true))
        .unwrap_or(false)
}

pub fn bind_background_completion_round(enabled: bool) {
    let _ = with_state(|s| s.bg_completion = enabled);
}

pub fn is_background_completion_round() -> bool {
    REACT_ROUND
        .try_with(|c| c.borrow().bg_completion)
        .ok()
        .unwrap_or(false)
}

pub fn bind_remote_delegation_progress_stage(stage: Option<&str>) {
    let _ = with_state(|s| {
        s.progress_stage = stage
            .filter(|st| !st.trim().is_empty())
            .map(|st| st.to_string())
    });
}

pub fn get_remote_delegation_progress_stage() -> Option<String> {
    REACT_ROUND
        .try_with(|c| c.borrow().progress_stage.clone())
        .ok()
        .flatten()
}

/// Bind the current chat-model invocation id; blank clears the slot - mirrors
/// Java `ModelCallIdContext.set`.
pub fn set_model_call_id(model_call_id: &str) {
    let trimmed = model_call_id.trim();
    let _ = with_state(|s| {
        s.model_call_id = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    });
}

/// Current chat-model invocation id, or `None` outside a bound scope - mirrors
/// Java `ModelCallIdContext.get` (which returns `""` for unset).
pub fn current_model_call_id() -> Option<String> {
    REACT_ROUND
        .try_with(|c| c.borrow().model_call_id.clone())
        .ok()
        .flatten()
}

/// Bind the live transcript snapshot for the in-flight rail dispatch; blank
/// clears the slot.
///
/// Java keeps one `AgentCallbackContext` per invoke with `setContext(context)`
/// called once, so rails always see the live `ModelContext`. Rust holds the
/// context behind `&mut` (the `ctx.context` field is a stale pre-loop clone),
/// and the JNI bridge cannot lend a `&mut` across the boundary - so the loop
/// publishes a fresh snapshot here right before firing rails, and the bridge
/// reads it to build the Java-side `RailModelContext`.
pub fn set_rail_context_messages(messages_json: &str) {
    let trimmed = messages_json.trim();
    let _ = with_state(|s| {
        s.rail_context_messages = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    });
}

/// Live transcript snapshot for the in-flight rail dispatch, if published.
pub fn current_rail_context_messages() -> Option<String> {
    REACT_ROUND
        .try_with(|c| c.borrow().rail_context_messages.clone())
        .ok()
        .flatten()
}

/// Clear the current chat-model invocation id - mirrors Java
/// `ModelCallIdContext.clear`.
pub fn clear_model_call_id() {
    let _ = with_state(|s| s.model_call_id = None);
}

pub fn bind_remote_delegation_progress_payload(payload: Option<RemoteDelegationProgressPayload>) {
    let _ = with_state(|s| s.progress_payload = payload);
}

pub fn get_remote_delegation_progress_payload() -> Option<RemoteDelegationProgressPayload> {
    REACT_ROUND
        .try_with(|c| c.borrow().progress_payload.clone())
        .ok()
        .flatten()
}

/// Stage from bound payload (if non-blank), else thread/task-local stage string.
/// Mirrors Java `remoteProgressStage()` — the raw payload stage is returned
/// (Java does not trim the value it reads).
pub fn remote_progress_stage() -> Option<String> {
    if let Some(payload) = get_remote_delegation_progress_payload() {
        if !payload.stage.trim().is_empty() {
            return Some(payload.stage);
        }
    }
    get_remote_delegation_progress_stage()
}

/// Mirrors Java `remoteProgressMessage()` (null-check only; blank values pass).
pub fn remote_progress_message() -> Option<String> {
    get_remote_delegation_progress_payload().and_then(|p| p.message)
}

/// Mirrors Java `remoteProgressMcpTaskId()` (null-check only).
pub fn remote_progress_mcp_task_id() -> Option<String> {
    get_remote_delegation_progress_payload().and_then(|p| p.mcp_task_id)
}

/// Mirrors Java `remoteProgressA2aTaskId()` (null-check only).
pub fn remote_progress_a2a_task_id() -> Option<String> {
    get_remote_delegation_progress_payload().and_then(|p| p.a2a_task_id)
}

/// Mirrors Java `remoteProgressToolName()` (null-check only).
pub fn remote_progress_tool_name() -> Option<String> {
    get_remote_delegation_progress_payload().and_then(|p| p.tool_name)
}

pub fn bind_mcp_async_task_progress_payload(payload: Option<McpAsyncTaskProgressPayload>) {
    let _ = with_state(|s| s.mcp_async_payload = payload);
}

pub fn get_mcp_async_task_progress_payload() -> Option<McpAsyncTaskProgressPayload> {
    REACT_ROUND
        .try_with(|c| c.borrow().mcp_async_payload.clone())
        .ok()
        .flatten()
}

/// Bind the agent stream event emitter for the current round scope - mirrors
/// Java `registerStreamEventEmitter` stashing the emitter in `ctx.extra`.
/// Silently no-op when no scope is bound (matches Java guard). The emitter is
/// held by `Arc` (not `Clone`).
pub fn set_stream_event_emitter(emitter: Arc<AgentStreamEventEmitter>) {
    let _ = with_state(|s| s.stream_event_emitter = Some(emitter));
}

/// Current round's agent stream event emitter, if registered - mirrors Java
/// `resolveStreamEventEmitter(ctx)`. Returns a cloned `Arc` handle (the emitter
/// is shared, not owned uniquely by the caller).
pub fn current_stream_event_emitter() -> Option<Arc<AgentStreamEventEmitter>> {
    REACT_ROUND
        .try_with(|c| c.borrow().stream_event_emitter.clone())
        .ok()
        .flatten()
}

/// Bind the background completion async emitter for the current round scope -
/// mirrors Java `registerStreamEventEmitter` stashing the async emitter in
/// `ctx.extra`. Held by `Arc` (not `Clone`), same as `stream_event_emitter`.
pub fn set_background_async_event_emitter(emitter: Arc<BackgroundCompletionAsyncEventEmitter>) {
    let _ = with_state(|s| s.background_async_event_emitter = Some(emitter));
}

/// Current round's background completion async emitter, if registered - mirrors
/// Java `resolveBackgroundAsyncEventEmitter(ctx)` reading `ctx.extra`.
pub fn current_background_async_event_emitter() -> Option<Arc<BackgroundCompletionAsyncEventEmitter>>
{
    REACT_ROUND
        .try_with(|c| c.borrow().background_async_event_emitter.clone())
        .ok()
        .flatten()
}

/// Bind the TaskScoped session used for OUTPUT `writeStream` routing within the
/// current task scope. Mirrors Java passing `TaskScopedAgentSessionApi` into
/// `executeAbility` so `session.writeStream` routes by `currentTaskId`.
pub fn set_task_scoped_session(session: Arc<TaskScopedAgentSessionApi>) {
    let _ = with_state(|s| s.task_scoped_session = Some(session));
}

/// Current TaskScoped session for OUTPUT writes, if bound.
pub fn current_task_scoped_session() -> Option<Arc<TaskScopedAgentSessionApi>> {
    REACT_ROUND
        .try_with(|c| c.borrow().task_scoped_session.clone())
        .ok()
        .flatten()
}

/// Clear all round-scoped state (within a bound scope) - mirrors Java
/// `clearTaskScope`.
pub fn clear_task_scope() {
    let _ = with_state(|s| *s = ReactRoundState::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bind_scope_sets_and_clears() {
        // outside scope: defaults
        assert!(current_task_id().is_none());
        assert_eq!(current_ua_turn_seq(), 0);
        assert!(!is_background_completion_round());

        bind_task_scope(Some("task-1".into()), async {
            assert_eq!(current_task_id().as_deref(), Some("task-1"));
            bind_ua_turn_seq(5);
            assert_eq!(current_ua_turn_seq(), 5);
            bind_background_completion_round(true);
            assert!(is_background_completion_round());

            set_stamp_round(2);
            assert_eq!(stamp_round_or_null(), Some(2));
            clear_stamp_round();
            assert_eq!(stamp_round_or_null(), None);

            let p = RemoteDelegationProgressPayload::new("sa", "working").with_mcp_task_id("m1");
            bind_remote_delegation_progress_payload(Some(p.clone()));
            assert_eq!(
                get_remote_delegation_progress_payload()
                    .as_ref()
                    .unwrap()
                    .mcp_task_id,
                p.mcp_task_id
            );

            clear_task_scope();
            assert!(current_task_id().is_none());
            assert!(!is_background_completion_round());
            42
        })
        .await;

        // back outside scope
        assert!(current_task_id().is_none());
    }

    #[tokio::test]
    async fn blank_task_id_treated_as_absent() {
        bind_task_scope(Some("   ".into()), async {
            assert!(current_task_id().is_none());
        })
        .await;
    }

    #[tokio::test]
    async fn mcp_async_payload_round_trip() {
        bind_task_scope(Some("t".into()), async {
            let payload = McpAsyncTaskProgressPayload::from_progress_fields(
                "working".to_string(),
                None,
                None,
            );
            bind_mcp_async_task_progress_payload(Some(payload));
            let v = get_mcp_async_task_progress_payload().unwrap();
            assert_eq!(v.stage(), "working");
        })
        .await;
    }

    #[tokio::test]
    async fn remote_progress_convenience_readers() {
        bind_task_scope(Some("t".into()), async {
            bind_remote_delegation_progress_stage(Some("tl-stage"));
            assert_eq!(remote_progress_stage().as_deref(), Some("tl-stage"));
            assert!(remote_progress_message().is_none());

            let p = RemoteDelegationProgressPayload::new("sa", "payload-stage")
                .with_message("hello")
                .with_mcp_task_id("m1")
                .with_a2a_task_id("a1")
                .with_tool_name("navi-agent");
            bind_remote_delegation_progress_payload(Some(p));
            assert_eq!(remote_progress_stage().as_deref(), Some("payload-stage"));
            assert_eq!(remote_progress_message().as_deref(), Some("hello"));
            assert_eq!(remote_progress_mcp_task_id().as_deref(), Some("m1"));
            assert_eq!(remote_progress_a2a_task_id().as_deref(), Some("a1"));
            assert_eq!(remote_progress_tool_name().as_deref(), Some("navi-agent"));
        })
        .await;
    }
}
