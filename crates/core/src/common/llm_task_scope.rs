//! LLM-round task-scope identity shared across layers: the per-task slots for
//! the ReAct task id, the background-completion flag, and the in-flight
//! chat-model invocation id (`model_call_id`).
//!
//! These three slots used to live in `duplexagent`'s `ReactRoundContext`
//! task-local; models-layer log tails (`model_call_id_aware_*` clients) and
//! the FFI bridges read them, so the storage sank here to keep the dependency
//! pointing down (2026-09-30, §5.1). A tokio `task_local!` only propagates
//! set/get inside its own `scope`: the scope is entered by `duplexagent`'s
//! `bind_task_scope` (co-entered with the round's own task-local), so readers
//! and writers must run inside that bound future. Outside it, setters no-op
//! and getters degrade to their defaults — same defensive semantics the
//! round context always had.

use std::cell::RefCell;

use tokio::task_local;

#[derive(Default)]
struct LlmTaskScopeState {
    task_id: Option<String>,
    bg_completion: bool,
    model_call_id: Option<String>,
}

task_local! {
    static LLM_TASK_SCOPE: RefCell<LlmTaskScopeState>;
}

fn with_state<R>(f: impl FnOnce(&mut LlmTaskScopeState) -> R) -> Option<R> {
    LLM_TASK_SCOPE.try_with(|c| f(&mut *c.borrow_mut())).ok()
}

/// Enter the LLM task scope for the duration of `future` with the given task
/// id. Called only by `duplexagent`'s `bind_task_scope`, which enters this
/// scope and the round context's task-local around the same future so the
/// slots stay consistent (a blank id is treated as absent, idempotent with
/// the caller's own filter).
pub async fn bind_scope<R, F>(task_id: Option<String>, future: F) -> R
where
    F: std::future::Future<Output = R>,
{
    let task_id = task_id.filter(|s| !s.trim().is_empty());
    let state = LlmTaskScopeState {
        task_id,
        ..Default::default()
    };
    LLM_TASK_SCOPE.scope(RefCell::new(state), future).await
}

/// Current ReAct round's task id, or `None` outside a bound scope.
pub fn current_task_id() -> Option<String> {
    LLM_TASK_SCOPE
        .try_with(|c| c.borrow().task_id.clone())
        .ok()
        .flatten()
}

/// Bind whether this round is a true background completion - mirrored by
/// `ReactRoundContext::bind_background_completion_round`.
pub fn bind_background_completion_round(enabled: bool) {
    if enabled {
        let _ = with_state(|s| s.bg_completion = true);
    } else {
        clear();
    }
}

/// Whether this round is a background completion round (default `false`
/// outside a bound scope).
pub fn is_background_completion_round() -> bool {
    LLM_TASK_SCOPE
        .try_with(|c| c.borrow().bg_completion)
        .ok()
        .unwrap_or(false)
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
    LLM_TASK_SCOPE
        .try_with(|c| c.borrow().model_call_id.clone())
        .ok()
        .flatten()
}

/// Clear the current chat-model invocation id - mirrors Java
/// `ModelCallIdContext.clear`.
pub fn clear_model_call_id() {
    let _ = with_state(|s| s.model_call_id = None);
}

/// Clear all three slots - Java `clearTaskScope` semantics (wipe every
/// task-scoped slot). Called by `ReactRoundContext::clear_task_scope` so the
/// round context and this scope reset together.
pub fn clear_all() {
    let _ = with_state(|s| {
        s.task_id = None;
        s.bg_completion = false;
        s.model_call_id = None;
    });
}

/// 仅退出后台补全轮次。任务与本次模型调用仍属于当前作用域。
pub(crate) fn clear() {
    let _ = with_state(|s| s.bg_completion = false);
}

#[tokio::test]
async fn clearing_round_preserves_ids_and_outer_scope() {
    clear();
    bind_scope(Some("outer".into()), async {
        bind_background_completion_round(true);
        bind_scope(Some("inner".into()), async {
            set_model_call_id("model");
            bind_background_completion_round(true);
            tokio::task::yield_now().await;
            clear();
            assert!(!is_background_completion_round());
            assert_eq!(current_task_id().as_deref(), Some("inner"));
            assert_eq!(current_model_call_id().as_deref(), Some("model"));
            clear_all();
            assert!(current_task_id().is_none());
            assert!(current_model_call_id().is_none());
        })
        .await;
        assert!(is_background_completion_round());
        assert_eq!(current_task_id().as_deref(), Some("outer"));
        bind_background_completion_round(false);
        assert!(!is_background_completion_round());
    })
    .await;
}
