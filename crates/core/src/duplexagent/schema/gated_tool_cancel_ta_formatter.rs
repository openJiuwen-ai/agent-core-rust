//! SPI for synthetic T*A* when a barge cancels a stale gated / sticky park.
//!
//! Mirrors Java `GatedToolCancelTaFormatter` (1:1 file mirror).
//!
//! **@Deprecated in Java**: use `GatedToolBargeCancelSupport.CancelTaFormatter`
//! via `GatedToolBargeCancelSupport.Handler` (rust:
//! [`crate::duplexagent::schema::gated_tool_barge_cancel_support::CancelTaFormatter`]).
//! The legacy DEFAULT copy is carried by
//! [`crate::duplexagent::schema::gated_tool_barge_cancel_support::DefaultCancelTaFormatter`]
//! (host + delegate variants); this mirror keeps the deprecated contract name
//! for file-level parity only.

use crate::duplexagent::schema::gated_cancel_side::GatedCancelSide;
use crate::duplexagent::schema::gated_tool_barge_cancel_support::{
    CancelTaFormatter, DefaultCancelTaFormatter,
};
use crate::duplexagent::schema::synthetic_ta_content::SyntheticTaContent;

/// Deprecated legacy SPI — mirrors Java `GatedToolCancelTaFormatter`.
/// Prefer [`crate::duplexagent::schema::gated_tool_barge_cancel_support::CancelTaFormatter`].
pub trait GatedToolCancelTaFormatter: Send + Sync {
    fn format(
        &self,
        tool_name: &str,
        parked_user_query: &str,
        side: GatedCancelSide,
    ) -> SyntheticTaContent;
}

/// Bridge the modern default copy to the deprecated contract name — rust
/// equivalent of Java `GatedToolCancelTaFormatter.DEFAULT` (the same legacy
/// host + delegate text, implemented once on
/// [`DefaultCancelTaFormatter`] under the modern `CancelTaFormatter` contract).
/// Lets deprecated host surfaces (`DuplexHostAgent.getGatedToolCancelTaFormatter`)
/// return the non-null Java default without duplicating the copy.
impl GatedToolCancelTaFormatter for DefaultCancelTaFormatter {
    fn format(
        &self,
        tool_name: &str,
        parked_user_query: &str,
        side: GatedCancelSide,
    ) -> SyntheticTaContent {
        <Self as CancelTaFormatter>::format(self, tool_name, parked_user_query, side)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The deprecated contract bridges to the same legacy copy as Java's
    /// `GatedToolCancelTaFormatter.DEFAULT` (host + delegate variants).
    #[test]
    fn deprecated_contract_matches_modern_default_copy() {
        let deprecated: &dyn GatedToolCancelTaFormatter = &DefaultCancelTaFormatter;
        let modern: &dyn CancelTaFormatter = &DefaultCancelTaFormatter;
        for (side, tool, query) in [
            (GatedCancelSide::Host, "search_poi", "找咖啡"),
            (GatedCancelSide::Delegate, "navi", ""),
        ] {
            let a = deprecated.format(tool, query, side);
            let b = modern.format(tool, query, side);
            assert_eq!(a, b);
            assert!(!a.tool_message_content.is_empty());
        }
    }
}
