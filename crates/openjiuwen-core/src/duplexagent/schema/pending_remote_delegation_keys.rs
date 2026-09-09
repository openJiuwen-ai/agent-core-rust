//! Key constants for pending remote (A2A) delegation state.
//! Mirrors Java `PendingRemoteDelegationKeys` (final class holding
//! `public static final String` constants), ported as a unit struct exposing
//! associated `&str` constants.

/// Key constants for pending remote (A2A) delegation state.
/// Mirrors Java `PendingRemoteDelegationKeys`.
pub struct PendingRemoteDelegationKeys;
impl PendingRemoteDelegationKeys {
    pub const STATE_KEY: &str = "openjiuwen.pending_remote_delegation";
    /// Delimiter inside a delegate session id: `<saSessionId>:delegate:<child>`.
    pub const DELEGATE_SESSION_INFIX: &str = ":delegate:";
    pub const REMOTE_BASE_URL: &str = "remote_base_url";
    pub const RESUME_ARG: &str = "resume";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delegate_infix_is_stable() {
        assert_eq!(
            PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX,
            ":delegate:"
        );
    }
}
