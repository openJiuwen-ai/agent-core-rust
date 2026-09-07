//! Which session buffer receives gated-cancel synthetic T*A* (SA host vs DA
//! child).
//!
//! Mirrors Java `GatedCancelSide` (1:1 file mirror).
//!
//! **@Deprecated in Java**: use `GatedToolBargeCancelSupport.Side` (rust:
//! [`crate::duplexagent::schema::gated_tool_barge_cancel_support`]).
//! Rust keeps this enum (no separate `Side` type exists — the support module
//! refers to this one) for file-level parity with the Java package.

/// Which session buffer receives gated-cancel synthetic T*A* (SA host vs DA
/// child). Mirrors Java `GatedCancelSide` (deprecated there in favor of
/// `GatedToolBargeCancelSupport.Side`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatedCancelSide {
    /// System-agent / host shared history (e.g. `navi-agent` tool_call).
    Host,
    /// Delegate child history (e.g. parked `poi_search`).
    Delegate,
}
