//! Optional host hook: on a new user turn, cancel stale gated sticky parks
//! and close SA/DA history with cancel mock T*A*.
//!
//! Mirrors Java `BargeGatedCancelHook` (1:1 file mirror).
//!
//! **@Deprecated in Java**: use `GatedToolBargeCancelSupport.Handler` (rust:
//! [`crate::duplexagent::schema::gated_tool_barge_cancel_support::GatedBargeCancelHandler`]).
//! Demo registers an implementation that owns `PendingGatedToolResumeStore` /
//! sticky scheduler; core invokes it before in-flight placeholders. This
//! mirror keeps the deprecated contract name for file-level parity only.

use crate::context::context_engine::ContextEngine;
use crate::duplexagent::schema::gated_tool_cancel_ta_formatter::GatedToolCancelTaFormatter;
use crate::session::agent_session::AgentSessionApi;

/// Deprecated legacy hook — mirrors Java `BargeGatedCancelHook`.
/// Prefer [`crate::duplexagent::schema::gated_tool_barge_cancel_support::GatedBargeCancelHandler`].
pub trait BargeGatedCancelHook: Send + Sync {
    /// @return true when a stale gated park was cancelled / closed
    fn on_new_user_turn(
        &self,
        context_engine: &mut ContextEngine,
        host_session: &AgentSessionApi,
        new_user_query: &str,
        cancel_ta_formatter: &dyn GatedToolCancelTaFormatter,
    ) -> bool;
}
