//! Loads conversation history to seed a new session before the first user
//! message. Mirrors Java `com.openjiuwen.core.context.SessionHistoryLoader`
//! (Java `core/context/` package) — moved here from
//! [`duplexagent::react`](crate::duplexagent::react) so the rust path mirrors
//! the Java package layout; re-exported from `duplexagent::react` for
//! back-compat.
//!
//! Invoked only when the session has no persisted `context` state yet.

use crate::foundation::llm::BaseMessage;
use crate::session::agent_session::AgentSessionApi;

/// Seed history loader. Returns user/assistant/tool messages only (no system),
/// or empty if none. Java is a `@FunctionalInterface` returning
/// `List<BaseMessage>`; Rust returns `Vec<BaseMessage>`.
pub trait SessionHistoryLoader: Send + Sync {
    /// `agent_id` from `ReactRuntimeConfig`, `session_id` is the current
    /// session id. Returns seed messages or empty.
    fn load(&self, agent_id: &str, session_id: &str) -> Vec<BaseMessage>;

    /// Session-aware load (deviceId / env available). Default delegates to
    /// [`SessionHistoryLoader::load`] - mirrors Java's default method.
    fn load_with_session(
        &self,
        agent_id: &str,
        session_id: &str,
        _session: &AgentSessionApi,
    ) -> Vec<BaseMessage> {
        self.load(agent_id, session_id)
    }
}
