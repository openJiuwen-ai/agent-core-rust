//! Narrow host-agent surface for orchestration/capability packages without
//! importing root-assembly `ReActControllerAgent`. Mirrors Java
//! `com.openjiuwen.core.duplexagent.base.DuplexHostAgent`.

use crate::duplexagent::base::duplex_controller_api::DuplexControllerApi;
use crate::duplexagent::schema::background_completion::BackgroundCompletionQueryFormatter;
use crate::duplexagent::schema::in_flight_placeholder::InFlightPlaceholderFormatter;
use crate::single_agent::ability::AbilityManager;
use crate::single_agent::card::AgentCard;

/// Host-agent surface for orchestration/capability packages. Mirrors Java
/// `DuplexHostAgent`.
pub trait DuplexHostAgent: Send + Sync {
    /// The host's duplex controller (java returns `DuplexControllerApi`,
    /// possibly null before init; `None` here mirrors that null). The
    /// background-completion publisher uses this to resolve the publish surface.
    fn get_duplex_controller(&self) -> Option<&dyn DuplexControllerApi>;

    fn get_ability_manager(&self) -> &dyn AbilityManager;

    fn get_card(&self) -> &AgentCard;

    /// Formatter for in-flight placeholder T/A; never falls back to null (java
    /// falls back to `DEFAULT`).
    fn get_in_flight_placeholder_formatter(&self) -> &dyn InFlightPlaceholderFormatter;

    /// When true, background-completion rounds publish via the async-summary
    /// path. Mirrors java `publishBackgroundCompletionAsAsyncSummary`.
    fn publish_background_completion_as_async_summary(&self) -> bool;

    /// Downcast this host agent to an [`AgentRef`] (an agent that can be passed
    /// to `ReactLoop::run` / `run_from_pending`), or `None` when the host is not
    /// an `AgentRef`. Mirrors Java's `ownerAgent instanceof AgentRef` (the react
    /// executor passes the owner to the react loop as the `BaseAgent` +
    /// `AgentRef` owner). The concrete `ReActControllerAgent` overrides this to
    /// `Some(self)`; until it sinks, `None` means the react loop runs without
    /// before-invoke rails - faithful to the "trait-before-impl" deferral.
    fn as_agent_ref(&self) -> Option<&dyn crate::single_agent::rail::AgentRef> {
        None
    }

    /// Resolve the background-completion query formatter from the host's runtime
    /// config. Java resolves this reflectively: `agent instanceof
    /// BackgroundCompletionQueryFormatterSource` else `agent.getRuntimeConfig()
    /// instanceof BackgroundCompletionQueryFormatterSource`. Rust has no
    /// reflection, so the host exposes its runtime-config formatter directly
    /// through this method (the future `ReActControllerAgent` impl delegates to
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
