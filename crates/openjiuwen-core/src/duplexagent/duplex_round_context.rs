//! Public round-context facade for application rails. Mirrors Java
//! `com.openjiuwen.core.duplexagent.DuplexRoundContext` (a final class of
//! static methods -> a unit struct of associated functions).
//!
//! Application / demo rails should use this instead of the raw
//! `schema::react_round_context` accessors. It is a pure facade: zero own
//! state, straight forwards to the underlying task-local state.
//!
//! Two deviations from Java worth calling out in one place:
//! - `bindTaskScope` - Java binds a plain `ThreadLocal` synchronously and does
//!   not need to reap it. Rust's task-local is async-scoped (the round state
//!   rides a `task_local!` across `.await` points), so the binding form here
//!   is the async [`rrc::bind_task_scope`]. Within a bound round the
//!   synchronous binders below (`bind_background_completion_round`,
//!   `clear_task_scope`, ...) behave exactly like the Java statics.
//! - `resolveContextEngine(ctx)` is NOT ported: Java's `ctx.extra` stores
//!   arbitrary objects (a live `ContextEngine` reference), but the rust
//!   `AgentCallbackContext.extra` is `HashMap<String, serde_json::Value>`
//!   (JSON-able only) - see the note in `schema::react_round_context`.
//!
//! See also [`DuplexDelegationSession`](crate::duplexagent::DuplexDelegationSession)
//! for the session-side sibling facade.

use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::schema::react_round_context as rrc;

/// Public facade - mirrors Java `DuplexRoundContext`.
pub struct DuplexRoundContext;

impl DuplexRoundContext {
    /// Extra key: rail-supplied assistant text that closes the current TA pair
    /// without a second LLM call. Mirrors Java
    /// `DuplexRoundContext.FORCE_FINISH_TA_ASSISTANT`.
    pub const FORCE_FINISH_TA_ASSISTANT: &str = rrc::FORCE_FINISH_TA_ASSISTANT;

    /// Extra-map key under which Java stashed the context engine. Mirrors Java
    /// `DuplexRoundContext.CONTEXT_ENGINE_EXTRA_KEY`.
    pub const CONTEXT_ENGINE_EXTRA_KEY: &str = rrc::CONTEXT_ENGINE_EXTRA_KEY;

    /// Mirrors Java `bindTaskScope` (async-scoped in rust — the round state
    /// rides a `task_local!` across `.await` points, so the binding form is the
    /// async [`rrc::bind_task_scope`]).
    pub async fn bind_task_scope<R, F>(task_id: Option<String>, future: F) -> R
    where
        F: std::future::Future<Output = R>,
    {
        rrc::bind_task_scope(task_id, future).await
    }

    /// Bind a background-completion round flag, cleared on `clear_task_scope`.
    /// Mirrors Java `bindBackgroundCompletionRound`.
    pub fn bind_background_completion_round(enabled: bool) {
        rrc::bind_background_completion_round(enabled);
    }

    /// Mirrors Java `isBackgroundCompletionRound`.
    pub fn is_background_completion_round() -> bool {
        rrc::is_background_completion_round()
    }

    /// Clear all round-scoped state within the bound scope. Mirrors Java
    /// `clearTaskScope`.
    pub fn clear_task_scope() {
        rrc::clear_task_scope();
    }

    /// Stage bound via
    /// [`bind_remote_delegation_progress_stage`](rrc::bind_remote_delegation_progress_stage),
    /// or `None` outside a bound scope. Mirrors Java
    /// `getRemoteDelegationProgressStage`.
    pub fn get_remote_delegation_progress_stage() -> Option<String> {
        rrc::get_remote_delegation_progress_stage()
    }

    /// Stage from bound payload (if non-blank), else task-local stage string.
    /// Mirrors Java `remoteProgressStage`.
    pub fn remote_progress_stage() -> Option<String> {
        rrc::remote_progress_stage()
    }

    /// Mirrors Java `remoteProgressMessage`.
    pub fn remote_progress_message() -> Option<String> {
        rrc::remote_progress_message()
    }

    /// Mirrors Java `remoteProgressMcpTaskId`.
    pub fn remote_progress_mcp_task_id() -> Option<String> {
        rrc::remote_progress_mcp_task_id()
    }

    /// Mirrors Java `remoteProgressA2aTaskId`.
    pub fn remote_progress_a2a_task_id() -> Option<String> {
        rrc::remote_progress_a2a_task_id()
    }

    /// Mirrors Java `remoteProgressToolName`.
    pub fn remote_progress_tool_name() -> Option<String> {
        rrc::remote_progress_tool_name()
    }

    /// MCP async task progress payload for the current round, if bound.
    /// Mirrors Java `getMcpAsyncTaskProgressPayload`.
    pub fn get_mcp_async_task_progress_payload() -> Option<McpAsyncTaskProgressPayload> {
        rrc::get_mcp_async_task_progress_payload()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_react_round_context() {
        assert_eq!(
            DuplexRoundContext::FORCE_FINISH_TA_ASSISTANT,
            "force_finish_ta_assistant"
        );
        assert_eq!(
            DuplexRoundContext::CONTEXT_ENGINE_EXTRA_KEY,
            "_react_context_engine"
        );
        assert_eq!(
            DuplexRoundContext::FORCE_FINISH_TA_ASSISTANT,
            rrc::FORCE_FINISH_TA_ASSISTANT
        );
    }

    #[tokio::test]
    async fn background_round_flag_bind_and_clear() {
        rrc::bind_task_scope(Some("bg-1".into()), async {
            assert!(!DuplexRoundContext::is_background_completion_round());
            DuplexRoundContext::bind_background_completion_round(true);
            assert!(DuplexRoundContext::is_background_completion_round());

            DuplexRoundContext::clear_task_scope();
            assert!(!DuplexRoundContext::is_background_completion_round());
        })
        .await;
    }

    #[tokio::test]
    async fn remote_progress_delegates_to_payload() {
        rrc::bind_task_scope(Some("bg-1".into()), async {
            rrc::bind_remote_delegation_progress_stage(Some("tl-stage"));
            assert_eq!(
                DuplexRoundContext::get_remote_delegation_progress_stage().as_deref(),
                Some("tl-stage")
            );

            let p = crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload::new(
                "sa",
                "payload-stage",
            )
            .with_message("hello")
            .with_mcp_task_id("m1")
            .with_a2a_task_id("a1")
            .with_tool_name("navi-agent");
            rrc::bind_remote_delegation_progress_payload(Some(p));
            assert_eq!(DuplexRoundContext::remote_progress_stage().as_deref(), Some("payload-stage"));
            assert_eq!(DuplexRoundContext::remote_progress_message().as_deref(), Some("hello"));
            assert_eq!(
                DuplexRoundContext::remote_progress_mcp_task_id().as_deref(),
                Some("m1")
            );
            assert_eq!(
                DuplexRoundContext::remote_progress_a2a_task_id().as_deref(),
                Some("a1")
            );
            assert_eq!(
                DuplexRoundContext::remote_progress_tool_name().as_deref(),
                Some("navi-agent")
            );
        })
        .await;
    }
}