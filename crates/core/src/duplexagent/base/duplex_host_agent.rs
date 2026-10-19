//! Narrow host-agent surface for orchestration/capability packages without
//! importing root-assembly `DuplexReActAgent`. Mirrors Java
//! `com.openjiuwen.core.duplexagent.base.DuplexHostAgent`.

use std::sync::Arc;

use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::base::duplex_controller_api::DuplexControllerApi;
use crate::duplexagent::duplex_controller::DuplexController;
use crate::duplexagent::schema::background_completion_query_formatter::BackgroundCompletionQueryFormatter;
use crate::duplexagent::schema::barge_gated_cancel_hook::BargeGatedCancelHook;
use crate::duplexagent::schema::gated_tool_barge_cancel_support::{
    DefaultCancelTaFormatter, GatedBargeCancelHandler,
};
use crate::duplexagent::schema::gated_tool_cancel_ta_formatter::GatedToolCancelTaFormatter;
use crate::duplexagent::schema::synthetic_ta_content::InFlightPlaceholderFormatter;
use crate::single_agent::ability::AbilityManager;
use crate::single_agent::agent_card::AgentCard;

/// Host-agent surface for orchestration/capability packages. Mirrors Java
/// `DuplexHostAgent`.
pub trait DuplexHostAgent: Send + Sync {
    /// The host's duplex controller (java returns `DuplexControllerApi`,
    /// possibly null before init; `None` here mirrors that null). The
    /// background-completion publisher uses this to resolve the publish surface.
    fn get_duplex_controller(&self) -> Option<&dyn DuplexControllerApi>;

    /// The host's duplex controller as an owned `Arc<DuplexController>`
    /// (concrete, not the `&dyn DuplexControllerApi` borrow above). The
    /// mcp.task direct-connection chain needs the *owned* controller because
    /// `AsyncTaskKwargs.controller` / `McpAsyncTaskContext.controller` hold
    /// `Arc<DuplexController>` (the async path calls concrete
    /// `DuplexController::stream`, which is not on the `DuplexControllerApi`
    /// trait) and the spawned background task must outlive the borrow. Java's
    /// `getDuplexController()` returns the concrete `Controller`; this mirrors
    /// it. Default `None` (the concrete `DuplexReActAgent` overrides it to
    /// `Some(Arc::clone(&self.controller))`).
    fn duplex_controller_arc(&self) -> Option<Arc<DuplexController>> {
        None
    }

    fn get_ability_manager(&self) -> &dyn AbilityManager;

    fn get_card(&self) -> &AgentCard;

    /// Formatter for in-flight placeholder T/A; never falls back to null (java
    /// falls back to `DEFAULT`).
    fn get_in_flight_placeholder_formatter(&self) -> &dyn InFlightPlaceholderFormatter;

    /// When true, background-completion rounds publish via the async-summary
    /// path. Mirrors java `publishBackgroundCompletionAsAsyncSummary`.
    fn publish_background_completion_as_async_summary(&self) -> bool;

    /// Optional demo hook cancelling stale gated parks on a new user turn —
    /// mirrors Java `DuplexHostAgent.getGatedBargeCancelHandler()` (null when
    /// the demo does not register one; rust defaults to `None`).
    fn get_gated_barge_cancel_handler(&self) -> Option<&dyn GatedBargeCancelHandler> {
        None
    }

    /// Deprecated legacy formatter getter — mirrors Java
    /// `DuplexHostAgent.getGatedToolCancelTaFormatter()` (default returns the
    /// non-null `GatedToolCancelTaFormatter.DEFAULT`).
    ///
    /// **@Deprecated in Java**: use [`Self::get_gated_barge_cancel_handler`] +
    /// `CancelTaFormatter`. The rust default returns the same legacy copy as
    /// Java's `DEFAULT` (bridged onto the deprecated contract from
    /// [`DefaultCancelTaFormatter`]).
    #[deprecated(note = "use get_gated_barge_cancel_handler()")]
    fn get_gated_tool_cancel_ta_formatter(&self) -> &dyn GatedToolCancelTaFormatter {
        &DefaultCancelTaFormatter
    }

    /// Deprecated legacy hook getter — mirrors Java
    /// `DuplexHostAgent.getBargeGatedCancelHook()` (default returns `null`).
    ///
    /// **@Deprecated in Java**: use [`Self::get_gated_barge_cancel_handler`].
    #[deprecated(note = "use get_gated_barge_cancel_handler()")]
    fn get_barge_gated_cancel_hook(&self) -> Option<&dyn BargeGatedCancelHook> {
        None
    }

    /// Progress U* formatter source — mirrors Java `DuplexReActAgent` exposing
    /// its `ReactRuntimeConfig` (a `ProgressQueryFormatterSource`) so
    /// `RemoteA2aProgressSpeakBridge` can resolve remote / MCP progress
    /// formatters. Default `None` (callers fall back to DEFAULT).
    fn get_progress_query_formatter_source(
        &self,
    ) -> Option<&dyn crate::duplexagent::schema::progress_query_formatter_source::ProgressQueryFormatterSource>
    {
        None
    }

    /// Demo async SSE sink (`McpAsyncTaskResultSink`) when installed on the
    /// duplex ability manager. Default `None` (core hosts without a sink).
    fn get_mcp_async_task_result_sink(&self) -> Option<Arc<dyn McpAsyncTaskResultSink>> {
        None
    }

    /// MCP async-task prompt config used for lifecycle prompt assembly (resume
    /// hint, completion prompts). The concrete `DuplexReActAgent` overrides this
    /// with its ability-manager config (demo `setDelegateResumeHintTemplate`);
    /// default falls back to [`McpAsyncTaskPromptConfig::default`].
    fn get_mcp_async_task_prompt_config(&self) -> McpAsyncTaskPromptConfig {
        McpAsyncTaskPromptConfig::default()
    }

    /// Downcast this host agent to an [`AgentRef`] (an agent that can be passed
    /// to `ReactLoop::run` / `run_from_pending`), or `None` when the host is not
    /// an `AgentRef`. Mirrors Java's `ownerAgent instanceof AgentRef` (the react
    /// executor passes the owner to the react loop as the `BaseAgent` +
    /// `AgentRef` owner). The concrete `DuplexReActAgent` overrides this to
    /// `Some(self)`; until it sinks, `None` means the react loop runs without
    /// before-invoke rails - faithful to the "trait-before-impl" deferral.
    fn as_agent_ref(&self) -> Option<&dyn crate::single_agent::rail::AgentRef> {
        None
    }

    /// The host's background-completion policy (mirrors Java resolving the
    /// policy from the host's runtime config). Default `None` — callers fall
    /// back to the default policy (Java `BackgroundCompletionPolicy.DEFAULT`).
    fn background_completion_policy(
        &self,
    ) -> Option<crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy>
    {
        None
    }

    /// Resolve the background-completion query formatter from the host's runtime
    /// config. Java resolves this reflectively: `agent instanceof
    /// BackgroundCompletionQueryFormatterSource` else `agent.getRuntimeConfig()
    /// instanceof BackgroundCompletionQueryFormatterSource`. Rust has no
    /// reflection, so the host exposes its runtime-config formatter directly
    /// through this method (the future `DuplexReActAgent` impl delegates to
    /// its `ReactRuntimeConfig`, which implements
    /// `BackgroundCompletionQueryFormatterSource`). Default `None` -> the
    /// controller/publisher falls back to
    /// `DefaultBackgroundCompletionQueryFormatter`.
    fn background_completion_query_formatter(
        &self,
    ) -> Option<&dyn BackgroundCompletionQueryFormatter> {
        None
    }
}
