//! Session reference contract consumed by the rail subsystem.
//!
//! The trait lives here in `session` because its downcast target
//! ([`AgentSessionApi`]) is session-domain; `single_agent::rail` re-exports it
//! so the rail seam (`AgentCallbackContext.session`) and external consumers
//! keep their paths (2026-09-30, moved from `single_agent::rail`).

/// Opaque session reference. Java holds `Session session`. Abstracted so
/// the rail subsystem cargo-tests without a real `Session`.
///
/// Java rails downcast `ctx.getSession() instanceof AgentSessionApi` to reach
/// the agent-session state surface (`get_state` / `update_state` / `session_id`).
/// Rust has no runtime `instanceof`; instead the concrete [`AgentSessionApi`]
/// implements this trait and overrides [`SessionRef::as_agent_session_api`] to
/// return `Some(self)`. A rail that needs the session calls
/// `ctx.session.and_then(|s| s.as_agent_session_api())`, which is a checked
/// downcast that returns `None` for any non-agent session — preserving the
/// Java semantics (operations are only meaningful on an agent session).
pub trait SessionRef: Send + Sync {
    /// Downcast this session reference to an [`AgentSessionApi`], or `None`
    /// when the underlying session is not an agent session. Mirrors Java's
    /// `session instanceof AgentSessionApi agentSession ? agentSession : null`.
    fn as_agent_session_api(&self) -> Option<&super::agent_session::AgentSessionApi> {
        None
    }
}
