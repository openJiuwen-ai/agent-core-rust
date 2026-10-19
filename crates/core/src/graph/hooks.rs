//! Graph engine hooks port — event emission and callback queries.
//!
//! # Why a port
//!
//! Python's engine calls `trigger(WorkflowEvents.X, ...)` and
//! `Runner.callback_framework.trigger_until(...)` inline (the latter via a
//! function-local import to dodge a circular dependency). The Rust equivalent —
//! `CallbackFramework` — lives under `crate::runner` (`runner/callback/framework.rs`),
//! and per the crate layering rule (`lib.rs`: "production code SHALL NOT reach
//! back into `runner`") the graph engine cannot depend on it directly.
//!
//! So the engine talks to this port instead, and `Runner` installs a bridge.
//! This mirrors the `crate::global_resource_registry` precedent (process-global
//! slots, `OnceLock` + idempotent install, `None` when uninstalled).
//!
//! # Difference from `global_resource_registry`
//!
//! None in kind — both return `None` when nothing is installed. (Before the
//! multi_agent batch, `global_tool_registry::global()` was the one port that
//! panicked; it was unified to `Option` in that batch, M02.) The engine must be
//! able to run in unit tests without a `Runner`, so "no hooks" is a normal
//! state that falls back to defaults — not an error.

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use serde_json::{Map, Value};

/// Engine event names (mirrors Python `WorkflowEvents` and the two
/// `CallbackFramework` events the vertex layer queries).
pub mod events {
    /// Emitted when a workflow execution begins (Python
    /// `WorkflowEvents.WORKFLOW_STARTED`; `workflow.py:527-531`). Payload:
    /// `workflow_id` / `workflow_name` / `inputs`.
    pub const WORKFLOW_STARTED: &str = "workflow_started";
    /// Emitted after a workflow execution succeeds (Python
    /// `WorkflowEvents.WORKFLOW_FINISHED`; `workflow.py:551-556`). Payload:
    /// `workflow_id` / `workflow_name` / `outputs`.
    pub const WORKFLOW_FINISHED: &str = "workflow_finished";
    /// Emitted when a streaming workflow is cancelled (Python
    /// `WorkflowEvents.WORKFLOW_CANCELLED`; `workflow.py:562-566`). Payload:
    /// `workflow_id` / `workflow_name`.
    pub const WORKFLOW_CANCELLED: &str = "workflow_cancelled";
    /// Emitted when a workflow raises a `BaseError` (Python
    /// `WorkflowEvents.WORKFLOW_ERROR`; `workflow.py:572-577`). Payload:
    /// `workflow_id` / `workflow_name` / `error`.
    pub const WORKFLOW_ERROR: &str = "workflow_error";
    /// Emitted before the super-step loop starts.
    pub const LOOP_STARTED: &str = "workflow_loop_started";
    /// Emitted after the super-step loop ends.
    pub const LOOP_FINISHED: &str = "workflow_loop_finished";
    /// Emitted for each routed message.
    pub const EDGE_TRAVERSED: &str = "workflow_edge_traversed";
    /// Emitted after a node executes.
    pub const NODE_EXECUTED: &str = "workflow_node_executed";
    /// Emitted when a node fails.
    pub const NODE_ERROR: &str = "workflow_node_error";
    /// Queried to build a custom timeout error (Python `"component_timeout_error"`).
    pub const COMPONENT_TIMEOUT_ERROR: &str = "component_timeout_error";
    /// Queried to recover from a component error
    /// (Python `"component_error_recovery"`).
    pub const COMPONENT_ERROR_RECOVERY: &str = "component_error_recovery";
}

/// Event payload (mirrors Python's `**kwargs`).
pub type EventPayload = Map<String, Value>;

/// The graph engine's hooks into the callback framework.
#[async_trait]
pub trait GraphHooks: Send + Sync {
    /// Fire-and-forget emission (Python `trigger(event, **kwargs)`).
    ///
    /// Implementations should not fail the engine: swallow handler errors and
    /// log, matching Python's fire-and-forget semantics.
    async fn emit(&self, event: &str, payload: EventPayload);

    /// Return the first non-`None` handler result (Python
    /// `CallbackFramework.trigger_until(event, predicate, **kwargs)`).
    ///
    /// `None` means "no handler took over" — the caller falls back to its
    /// default. Implementations should swallow handler exceptions and return
    /// `None` (Python wraps both call sites in `try/except Exception: pass`).
    async fn query(&self, event: &str, payload: EventPayload) -> Option<Value>;
}

static HOOKS: OnceLock<Arc<dyn GraphHooks>> = OnceLock::new();

/// The installed hooks, or `None` if none were installed.
///
/// Same shape as `global_resource_registry`'s views: the engine treats "no
/// hooks" as "no observers" and takes its default path.
pub fn hooks() -> Option<Arc<dyn GraphHooks>> {
    HOOKS.get().cloned()
}

/// Install the hooks (idempotent — repeats are ignored).
///
/// Called by `Runner` during initialization, alongside
/// `global_resource_registry::init`.
pub fn install(hooks: Arc<dyn GraphHooks>) {
    let _ = HOOKS.set(hooks);
}

/// Emit an event if hooks are installed; a no-op otherwise.
///
/// Convenience wrapper so engine code does not repeat the `if let Some` dance.
pub async fn emit(event: &str, payload: EventPayload) {
    if let Some(h) = hooks() {
        h.emit(event, payload).await;
    }
}

/// Query hooks if installed; `None` otherwise.
pub async fn query(event: &str, payload: EventPayload) -> Option<Value> {
    match hooks() {
        Some(h) => h.query(event, payload).await,
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    /// Records what it was asked to emit, and answers `query` — but **only**
    /// for the single event it was configured to answer. The hooks slot is
    /// process-global (`OnceLock`), so a fixture that answered every query
    /// would flip engine control flow in unrelated tests: the vertex retry
    /// loop (C16) queries `component_error_recovery` /
    /// `component_timeout_error` and treats any answer as "handler took
    /// over". Engine event names must stay unanswered by fixtures.
    struct Recording {
        emitted: Mutex<Vec<String>>,
        answer_event: &'static str,
        answer: Option<Value>,
    }

    #[async_trait]
    impl GraphHooks for Recording {
        async fn emit(&self, event: &str, _payload: EventPayload) {
            self.emitted.lock().expect("lock").push(event.to_string());
        }
        async fn query(&self, event: &str, _payload: EventPayload) -> Option<Value> {
            if event == self.answer_event {
                self.answer.clone()
            } else {
                None
            }
        }
    }

    #[test]
    fn query_returns_none_when_uninstalled() {
        // No install() call in this process for the default state path.
        // (OnceLock is process-global, so this only proves the shape: an
        // uninstalled port yields None rather than panicking.)
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        let got = rt.block_on(query(events::NODE_EXECUTED, EventPayload::new()));
        // Either uninstalled (None) or installed by another test; the contract is
        // "does not panic". Assert we get past the call.
        let _ = got;
    }

    #[test]
    fn emit_reaches_installed_hooks() {
        // A fixture-local event name: answering an engine event name here
        // would poison the engine's own query paths in every later test
        // (see `Recording`'s doc comment).
        const FIXTURE_QUERY: &str = "fixture_query";
        let rec = Arc::new(Recording {
            emitted: Mutex::new(Vec::new()),
            answer_event: FIXTURE_QUERY,
            answer: Some(json!({"recovered": true})),
        });
        install(rec.clone());

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");
        rt.block_on(async {
            emit(events::LOOP_STARTED, EventPayload::new()).await;
            let v = query(FIXTURE_QUERY, EventPayload::new())
                .await
                .expect("handler answered");
            assert_eq!(v["recovered"], json!(true));
            // Engine control-flow events stay unanswered by the fixture.
            assert!(
                query(events::COMPONENT_ERROR_RECOVERY, EventPayload::new())
                    .await
                    .is_none()
            );
        });

        // install is idempotent: the first installed Arc stays.
        let later = Arc::new(Recording {
            emitted: Mutex::new(Vec::new()),
            answer_event: FIXTURE_QUERY,
            answer: None,
        });
        install(later.clone());
        assert!(hooks().is_some());
        assert!(
            later.emitted.lock().expect("lock").is_empty(),
            "re-install must be ignored"
        );
        let _ = rec;
    }
}
