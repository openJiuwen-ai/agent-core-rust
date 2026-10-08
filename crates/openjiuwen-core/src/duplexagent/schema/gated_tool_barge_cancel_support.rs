//! Gated-tool barge-cancel support (schema): SPI for cancelling a stale
//! gated / sticky park when a new user turn arrives. The demo registers a
//! `GatedBargeCancelHandler` on `ReactRuntimeConfig`; `RoutingEventHandler`
//! invokes it on new user turns.
//!
//! Mirrors Java `GatedToolBargeCancelSupport` (1:1 file mirror) — the file
//! carries the nested `CancelTaFormatter` / `Handler` contracts and the
//! `CancelTaFormatter.DEFAULT` copy. `Side` maps to the standalone (Java
//! deprecated) [`GatedCancelSide`] enum — rust keeps a single side type for
//! both.

use crate::context::context_engine::ContextEngine;
use crate::duplexagent::schema::gated_cancel_side::GatedCancelSide;
use crate::duplexagent::schema::synthetic_ta_content::SyntheticTaContent;
use crate::session::agent_session::AgentSessionApi;

/// SPI for synthetic T*A* when a barge cancels a stale gated / sticky park.
/// Mirrors Java `GatedToolBargeCancelSupport.CancelTaFormatter`.
pub trait CancelTaFormatter: Send + Sync {
    fn format(
        &self,
        tool_name: &str,
        parked_user_query: &str,
        side: GatedCancelSide,
    ) -> SyntheticTaContent;
}

/// Default formatter — mirrors Java
/// `GatedToolCancelTaFormatter.DEFAULT` wrapped by
/// `GatedToolBargeCancelSupport.CancelTaFormatter.DEFAULT` (host + delegate
/// copies).
pub struct DefaultCancelTaFormatter;

impl CancelTaFormatter for DefaultCancelTaFormatter {
    fn format(
        &self,
        tool_name: &str,
        parked_user_query: &str,
        side: GatedCancelSide,
    ) -> SyntheticTaContent {
        // Java `GatedToolCancelTaFormatter.DEFAULT` uses the raw name
        // (`toolName != null ? toolName : ""`, NOT trimmed).
        let name = tool_name;
        let query_part = if parked_user_query.trim().is_empty() {
            String::new()
        } else {
            format!("「{}」", parked_user_query.trim())
        };
        match side {
            GatedCancelSide::Delegate => SyntheticTaContent::new(
                &format!(
                    "[synthetic/gated_cancel] {}{} 已取消，未执行。",
                    name, query_part
                ),
                &format!("上一轮门控工具 {} 已因用户新请求取消。", name),
            ),
            GatedCancelSide::Host => SyntheticTaContent::new(
                &format!(
                    "[synthetic/gated_cancel] {}{} 已因用户新请求取消，不再等待批准执行。",
                    name, query_part
                ),
                &format!("已取消上一轮待执行的 {}，先处理您的新问题。", name),
            ),
        }
    }
}

/// Demo implements and registers on `ReactRuntimeConfig` — mirrors Java
/// `GatedToolBargeCancelSupport.Handler`.
pub trait GatedBargeCancelHandler: Send + Sync {
    /// @return true when a stale gated park was cancelled / closed
    fn on_new_user_turn(
        &self,
        context_engine: &mut ContextEngine,
        host_session: &AgentSessionApi,
        new_user_query: &str,
    ) -> bool;

    /// Override for custom cancel T*A* copy; default matches the legacy text.
    fn cancel_ta_formatter(&self) -> &dyn CancelTaFormatter {
        &DefaultCancelTaFormatter
    }
}
