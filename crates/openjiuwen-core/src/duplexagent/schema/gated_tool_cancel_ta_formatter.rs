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
