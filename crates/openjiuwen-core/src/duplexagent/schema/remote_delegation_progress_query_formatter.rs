//! SPI for remote-delegation progress `U*` query text.
//!
//! Mirrors Java `RemoteDelegationProgressQueryFormatter` (1:1 file mirror,
//! `@FunctionalInterface` with a `DEFAULT` lambda). Resolved via
//! `ProgressQueryFormatterSource` (ReactRuntimeConfig implements it); the
//! default matches Java's `DEFAULT` (legacy `buildSyntheticUserQuery`).

use super::remote_delegation_progress_payload::RemoteDelegationProgressPayload;

/// Mirrors Java `RemoteDelegationProgressQueryFormatter` — injectable U*
/// query text for remote-delegation progress rounds. Resolved via
/// `ProgressQueryFormatterSource` (ReactRuntimeConfig implements it); the
/// default matches Java's `DEFAULT` (legacy `buildSyntheticUserQuery`).
pub trait RemoteDelegationProgressQueryFormatter: Send + Sync {
    fn format(&self, payload: &RemoteDelegationProgressPayload) -> String;
}

/// Default formatter — mirrors Java `RemoteDelegationProgressQueryFormatter.DEFAULT`.
pub struct DefaultRemoteDelegationProgressQueryFormatter;

impl RemoteDelegationProgressQueryFormatter for DefaultRemoteDelegationProgressQueryFormatter {
    fn format(&self, payload: &RemoteDelegationProgressPayload) -> String {
        RemoteDelegationProgressPayload::build_synthetic_user_query(Some(payload))
    }
}
