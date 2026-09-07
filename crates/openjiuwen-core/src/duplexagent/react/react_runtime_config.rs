//! Runtime configuration for `ReactLoop` (model, prompt, iterations, context).
//! Mirrors Java `ReactRuntimeConfig`.
//!
//! Java `contextProcessors` is `List<ContextEngine.ProcessorSpec>`; rust uses
//! `Vec<ProcessorSpec>` from `context_engine::schema`. `historyMessages` is
//! `Vec<BaseMessage>`. Implements `BackgroundCompletionQueryFormatterSource`.

use crate::context_engine::schema::ProcessorSpec;
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_query_formatter::DefaultMcpAsyncTaskProgressQueryFormatter;
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_query_formatter::McpAsyncTaskProgressQueryFormatter;
use crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy;
use crate::duplexagent::schema::background_completion_query_formatter::{
    BackgroundCompletionQueryFormatter, DefaultBackgroundCompletionQueryFormatter,
};
use crate::duplexagent::schema::gated_tool_barge_cancel_support::GatedBargeCancelHandler;
use crate::duplexagent::schema::remote_delegation_progress_query_formatter::DefaultRemoteDelegationProgressQueryFormatter;
use crate::duplexagent::schema::remote_delegation_progress_query_formatter::RemoteDelegationProgressQueryFormatter;
use crate::duplexagent::schema::synthetic_ta_content::{
    DefaultInFlightPlaceholderFormatter, InFlightPlaceholderFormatter,
};
use crate::foundation::llm::BaseMessage;
use crate::single_agent::react_agent_config::ReActAgentConfig;

use super::background_completion_policy::BackgroundCompletionPolicyBuilder;
use super::tool_exposure_policy::ToolExposurePolicy;
use crate::context_engine::session_history_loader::SessionHistoryLoader;
use std::sync::Arc;

#[derive(Clone)]
pub struct ReactRuntimeConfig {
    react_config: ReActAgentConfig,
    system_prompt: String,
    background_completion_system_prompt: Option<String>,
    remote_delegation_progress_system_prompt: Option<String>,
    background_completion_query_formatter: Arc<dyn BackgroundCompletionQueryFormatter>,
    in_flight_placeholder_formatter: Arc<dyn InFlightPlaceholderFormatter>,
    remote_delegation_progress_query_formatter: Arc<dyn RemoteDelegationProgressQueryFormatter>,
    mcp_async_task_progress_query_formatter: Arc<dyn McpAsyncTaskProgressQueryFormatter>,
    /// Optional demo hook cancelling stale gated parks on a new user turn —
    /// mirrors Java `gatedBargeCancelHandler` (null when the demo does not
    /// register one).
    gated_barge_cancel_handler: Option<Arc<dyn GatedBargeCancelHandler>>,
    background_completion_policy: BackgroundCompletionPolicy,
    foreground_tool_policy: ToolExposurePolicy,
    context_processors: Vec<ProcessorSpec>,
    history_messages: Vec<BaseMessage>,
    agent_id: Option<String>,
    session_history_loader: Option<Arc<dyn SessionHistoryLoader>>,
    llm_streaming: bool,
}

impl ReactRuntimeConfig {
    /// Mirror Java 2-arg ctor (no processors/history).
    pub fn new(react_config: ReActAgentConfig, system_prompt: impl Into<String>) -> Self {
        Self::builder()
            .react_config(react_config)
            .system_prompt(system_prompt)
            .build()
    }

    /// Mirror Java 4-arg legacy ctor (processors + history).
    pub fn with_processors_and_history(
        react_config: ReActAgentConfig,
        system_prompt: impl Into<String>,
        context_processors: Vec<ProcessorSpec>,
        history_messages: Vec<BaseMessage>,
    ) -> Self {
        Self::builder()
            .react_config(react_config)
            .system_prompt(system_prompt)
            .context_processors(context_processors)
            .history_messages(history_messages)
            .build()
    }

    pub fn react_config(&self) -> &ReActAgentConfig {
        &self.react_config
    }
    pub fn system_prompt(&self) -> &str {
        &self.system_prompt
    }
    pub fn background_completion_system_prompt(&self) -> Option<&str> {
        self.background_completion_system_prompt.as_deref()
    }
    pub fn remote_delegation_progress_system_prompt(&self) -> Option<&str> {
        self.remote_delegation_progress_system_prompt.as_deref()
    }
    pub fn background_completion_query_formatter(&self) -> &dyn BackgroundCompletionQueryFormatter {
        self.background_completion_query_formatter.as_ref()
    }
    pub fn in_flight_placeholder_formatter(&self) -> &dyn InFlightPlaceholderFormatter {
        self.in_flight_placeholder_formatter.as_ref()
    }
    pub fn remote_delegation_progress_query_formatter(
        &self,
    ) -> &dyn RemoteDelegationProgressQueryFormatter {
        self.remote_delegation_progress_query_formatter.as_ref()
    }
    pub fn mcp_async_task_progress_query_formatter(
        &self,
    ) -> &dyn McpAsyncTaskProgressQueryFormatter {
        self.mcp_async_task_progress_query_formatter.as_ref()
    }
    pub fn gated_barge_cancel_handler(&self) -> Option<&dyn GatedBargeCancelHandler> {
        self.gated_barge_cancel_handler.as_deref()
    }
    pub fn background_completion_policy(&self) -> &BackgroundCompletionPolicy {
        &self.background_completion_policy
    }
    /// Independent FG tool-table filter. Mirrors Java `getForegroundToolPolicy`.
    pub fn foreground_tool_policy(&self) -> &ToolExposurePolicy {
        &self.foreground_tool_policy
    }
    pub fn context_processors(&self) -> &[ProcessorSpec] {
        &self.context_processors
    }
    /// Static history for tests only; production cross-session seed uses
    /// `session_history_loader`. Mirrors Java `getHistoryMessages`.
    pub fn history_messages(&self) -> &[BaseMessage] {
        &self.history_messages
    }
    pub fn agent_id(&self) -> Option<&str> {
        self.agent_id.as_deref()
    }
    pub fn session_history_loader(&self) -> Option<&dyn SessionHistoryLoader> {
        self.session_history_loader.as_deref()
    }
    /// When true, `ReactLoop` prefers `model.stream()` and enables agent-event
    /// streaming. Mirrors Java `isLlmStreaming`.
    pub fn is_llm_streaming(&self) -> bool {
        self.llm_streaming
    }

    pub fn builder() -> ReactRuntimeConfigBuilder {
        ReactRuntimeConfigBuilder::default()
    }
}

/// `ReactRuntimeConfig` resolves a query formatter without depending on the
/// react runtime config - mirrors Java `BackgroundCompletionQueryFormatterSource`.
impl crate::duplexagent::schema::background_completion_query_formatter_source::BackgroundCompletionQueryFormatterSource
    for ReactRuntimeConfig
{
    fn background_completion_query_formatter(&self) -> &dyn BackgroundCompletionQueryFormatter {
        ReactRuntimeConfig::background_completion_query_formatter(self)
    }
}

/// Mirrors Java `ProgressQueryFormatterSource`: progress publishers resolve
/// the remote-delegation / MCP async-task U* formatters from here.
impl crate::duplexagent::schema::progress_query_formatter_source::ProgressQueryFormatterSource
    for ReactRuntimeConfig
{
    fn remote_delegation_progress_query_formatter(
        &self,
    ) -> &dyn RemoteDelegationProgressQueryFormatter {
        ReactRuntimeConfig::remote_delegation_progress_query_formatter(self)
    }
    fn mcp_async_task_progress_query_formatter(&self) -> &dyn McpAsyncTaskProgressQueryFormatter {
        ReactRuntimeConfig::mcp_async_task_progress_query_formatter(self)
    }
}

#[derive(Default)]
pub struct ReactRuntimeConfigBuilder {
    react_config: Option<ReActAgentConfig>,
    system_prompt: String,
    background_completion_system_prompt: Option<String>,
    remote_delegation_progress_system_prompt: Option<String>,
    background_completion_query_formatter: Option<Arc<dyn BackgroundCompletionQueryFormatter>>,
    in_flight_placeholder_formatter: Option<Arc<dyn InFlightPlaceholderFormatter>>,
    remote_delegation_progress_query_formatter:
        Option<Arc<dyn RemoteDelegationProgressQueryFormatter>>,
    mcp_async_task_progress_query_formatter: Option<Arc<dyn McpAsyncTaskProgressQueryFormatter>>,
    gated_barge_cancel_handler: Option<Arc<dyn GatedBargeCancelHandler>>,
    background_completion_policy: Option<BackgroundCompletionPolicy>,
    foreground_tool_policy: Option<ToolExposurePolicy>,
    context_processors: Vec<ProcessorSpec>,
    history_messages: Vec<BaseMessage>,
    agent_id: Option<String>,
    session_history_loader: Option<Arc<dyn SessionHistoryLoader>>,
    llm_streaming: bool,
}

impl ReactRuntimeConfigBuilder {
    pub fn react_config(mut self, react_config: ReActAgentConfig) -> Self {
        self.react_config = Some(react_config);
        self
    }
    pub fn system_prompt(mut self, system_prompt: impl Into<String>) -> Self {
        self.system_prompt = system_prompt.into();
        self
    }
    pub fn background_completion_system_prompt(mut self, prompt: Option<String>) -> Self {
        self.background_completion_system_prompt = prompt;
        self
    }
    pub fn remote_delegation_progress_system_prompt(mut self, prompt: Option<String>) -> Self {
        self.remote_delegation_progress_system_prompt = prompt;
        self
    }
    pub fn background_completion_query_formatter(
        mut self,
        formatter: Arc<dyn BackgroundCompletionQueryFormatter>,
    ) -> Self {
        self.background_completion_query_formatter = Some(formatter);
        self
    }
    pub fn in_flight_placeholder_formatter(
        mut self,
        formatter: Arc<dyn InFlightPlaceholderFormatter>,
    ) -> Self {
        self.in_flight_placeholder_formatter = Some(formatter);
        self
    }
    pub fn remote_delegation_progress_query_formatter(
        mut self,
        formatter: Arc<dyn RemoteDelegationProgressQueryFormatter>,
    ) -> Self {
        self.remote_delegation_progress_query_formatter = Some(formatter);
        self
    }
    pub fn mcp_async_task_progress_query_formatter(
        mut self,
        formatter: Arc<dyn McpAsyncTaskProgressQueryFormatter>,
    ) -> Self {
        self.mcp_async_task_progress_query_formatter = Some(formatter);
        self
    }
    pub fn gated_barge_cancel_handler(mut self, handler: Arc<dyn GatedBargeCancelHandler>) -> Self {
        self.gated_barge_cancel_handler = Some(handler);
        self
    }
    pub fn background_completion_policy(mut self, policy: BackgroundCompletionPolicy) -> Self {
        self.background_completion_policy = Some(policy);
        self
    }
    pub fn foreground_tool_policy(mut self, policy: ToolExposurePolicy) -> Self {
        self.foreground_tool_policy = Some(policy);
        self
    }
    /// Mirror Java builder `foregroundToolExposure(map)`: parse a
    /// `ToolExposurePolicy` from a JSON map (demo SPI / config blob). Absent
    /// or unparsable -> leave the legacy seed fallback in place.
    pub fn foreground_tool_exposure(mut self, value: &serde_json::Value) -> Self {
        if let Some(policy) = ToolExposurePolicy::from_map(value) {
            self.foreground_tool_policy = Some(policy);
        }
        self
    }
    pub fn context_processors(mut self, processors: Vec<ProcessorSpec>) -> Self {
        self.context_processors = processors;
        self
    }
    pub fn history_messages(mut self, messages: Vec<BaseMessage>) -> Self {
        self.history_messages = messages;
        self
    }
    pub fn agent_id(mut self, agent_id: impl Into<String>) -> Self {
        self.agent_id = Some(agent_id.into());
        self
    }
    pub fn session_history_loader(mut self, loader: Arc<dyn SessionHistoryLoader>) -> Self {
        self.session_history_loader = Some(loader);
        self
    }
    pub fn llm_streaming(mut self, llm_streaming: bool) -> Self {
        self.llm_streaming = llm_streaming;
        self
    }
    /// Mirror Java `Builder.backgroundCompletion(Object)`: parse a
    /// `BackgroundCompletionPolicy` from a JSON map (demo SPI / config blob).
    /// Unparsable map -> keep the builder's current policy (explicit value or
    /// the `DEFAULT` seed), never overwrite with a default (Java keeps the
    /// current builder default when `fromMap` returns null).
    pub fn background_completion(mut self, value: &serde_json::Value) -> Self {
        if let Some(policy) = BackgroundCompletionPolicy::from_map(value) {
            self.background_completion_policy = Some(policy);
        }
        self
    }
    /// Mirror Java `Builder.mergeFrom(ReactRuntimeConfig)`: copy every field
    /// from an existing config (for demo SPI overlays). Strategy objects are
    /// `Arc`-shared, like Java's reference copy.
    pub fn merge_from(mut self, other: &ReactRuntimeConfig) -> Self {
        self.react_config = Some(other.react_config.clone());
        self.system_prompt = other.system_prompt.clone();
        self.background_completion_system_prompt =
            other.background_completion_system_prompt.clone();
        self.remote_delegation_progress_system_prompt =
            other.remote_delegation_progress_system_prompt.clone();
        self.background_completion_query_formatter =
            Some(Arc::clone(&other.background_completion_query_formatter));
        self.in_flight_placeholder_formatter =
            Some(Arc::clone(&other.in_flight_placeholder_formatter));
        self.remote_delegation_progress_query_formatter = Some(Arc::clone(
            &other.remote_delegation_progress_query_formatter,
        ));
        self.mcp_async_task_progress_query_formatter =
            Some(Arc::clone(&other.mcp_async_task_progress_query_formatter));
        self.background_completion_policy = Some(other.background_completion_policy.clone());
        self.foreground_tool_policy = Some(other.foreground_tool_policy.clone());
        self.context_processors = other.context_processors.clone();
        self.history_messages = other.history_messages.clone();
        self.agent_id = other.agent_id.clone();
        self.session_history_loader = other.session_history_loader.clone();
        self.gated_barge_cancel_handler = other.gated_barge_cancel_handler.clone();
        self.llm_streaming = other.llm_streaming;
        self
    }

    /// Mirror Java `build()` (throws when `reactConfig == null`) as `Result`.
    pub fn build(self) -> ReactRuntimeConfig {
        let react_config = self.react_config.expect("reactConfig is required");
        let bg_policy = self
            .background_completion_policy
            .unwrap_or_else(|| BackgroundCompletionPolicyBuilder::default().build());
        let fg_policy = self.foreground_tool_policy.unwrap_or_else(|| {
            // Compat seed: hide BG_allow tools on FG (matches legacy
            // `excludeBackgroundOnlyTools`).
            ToolExposurePolicy::legacy_hide_background_allow_list(&bg_policy)
        });
        ReactRuntimeConfig {
            react_config,
            system_prompt: self.system_prompt,
            background_completion_system_prompt: self.background_completion_system_prompt,
            remote_delegation_progress_system_prompt: self.remote_delegation_progress_system_prompt,
            background_completion_query_formatter: self
                .background_completion_query_formatter
                .unwrap_or_else(|| Arc::new(DefaultBackgroundCompletionQueryFormatter)),
            in_flight_placeholder_formatter: self
                .in_flight_placeholder_formatter
                .unwrap_or_else(|| Arc::new(DefaultInFlightPlaceholderFormatter)),
            remote_delegation_progress_query_formatter: self
                .remote_delegation_progress_query_formatter
                .unwrap_or_else(|| Arc::new(DefaultRemoteDelegationProgressQueryFormatter)),
            mcp_async_task_progress_query_formatter: self
                .mcp_async_task_progress_query_formatter
                .unwrap_or_else(|| Arc::new(DefaultMcpAsyncTaskProgressQueryFormatter)),
            gated_barge_cancel_handler: self.gated_barge_cancel_handler,
            background_completion_policy: bg_policy,
            foreground_tool_policy: fg_policy,
            context_processors: self.context_processors,
            history_messages: self.history_messages,
            agent_id: self.agent_id,
            session_history_loader: self.session_history_loader,
            llm_streaming: self.llm_streaming,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_uses_defaults_for_formatters_and_policy() {
        let cfg = ReactRuntimeConfig::new(ReActAgentConfig::new(), "sys prompt");
        assert_eq!(cfg.system_prompt(), "sys prompt");
        // default formatters
        let _ = cfg.background_completion_query_formatter();
        let _ = cfg.in_flight_placeholder_formatter();
        assert_eq!(cfg.context_processors().len(), 0);
        assert!(cfg.history_messages().is_empty());
        assert!(!cfg.is_llm_streaming());
        assert!(cfg.agent_id().is_none());
    }

    #[test]
    fn with_processors_and_history_carries_them() {
        let spec = ProcessorSpec::default();
        let msg = BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("seed".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        let cfg = ReactRuntimeConfig::with_processors_and_history(
            ReActAgentConfig::new(),
            "sys",
            vec![spec],
            vec![msg],
        );
        assert_eq!(cfg.context_processors().len(), 1);
        assert_eq!(cfg.history_messages().len(), 1);
    }

    #[test]
    fn builder_sets_all_fields() {
        let cfg = ReactRuntimeConfig::builder()
            .react_config(ReActAgentConfig::new())
            .system_prompt("p")
            .background_completion_system_prompt(Some("bg".to_string()))
            .remote_delegation_progress_system_prompt(Some("rd".to_string()))
            .agent_id("agent-1")
            .llm_streaming(true)
            .build();
        assert_eq!(cfg.background_completion_system_prompt(), Some("bg"));
        assert_eq!(cfg.remote_delegation_progress_system_prompt(), Some("rd"));
        assert_eq!(cfg.agent_id(), Some("agent-1"));
        assert!(cfg.is_llm_streaming());
    }

    #[test]
    #[should_panic(expected = "reactConfig is required")]
    fn build_without_react_config_panics() {
        ReactRuntimeConfig::builder().system_prompt("p").build();
    }

    #[test]
    fn background_completion_parses_valid_map() {
        use crate::duplexagent::react::background_completion_policy::CommitTarget;
        let cfg = ReactRuntimeConfig::builder()
            .react_config(ReActAgentConfig::new())
            .background_completion(&serde_json::json!({
                "tool_exposure": {"mode": "all"},
                "commit_target": "main_shared"
            }))
            .build();
        assert_eq!(
            cfg.background_completion_policy().commit_target(),
            CommitTarget::MainShared
        );
    }

    #[test]
    fn background_completion_unparseable_keeps_existing_policy() {
        use crate::duplexagent::react::background_completion_policy::{
            CommitTarget, ToolExposureMode,
        };
        let explicit = BackgroundCompletionPolicy::builder()
            .tool_exposure_mode(ToolExposureMode::All)
            .commit_target(CommitTarget::MainShared)
            .build();
        // First set an explicit policy, then an unparseable map must NOT reset
        // it to NONE/ISOLATED_ONLY (mirrors Java keeping current builder value).
        let cfg = ReactRuntimeConfig::builder()
            .react_config(ReActAgentConfig::new())
            .background_completion_policy(explicit)
            .background_completion(&serde_json::Value::Null)
            .build();
        assert_eq!(
            cfg.background_completion_policy().tool_exposure_mode(),
            ToolExposureMode::All
        );
        assert_eq!(
            cfg.background_completion_policy().commit_target(),
            CommitTarget::MainShared
        );
    }

    #[test]
    fn background_completion_default_seed_when_never_set() {
        // No explicit policy + unparseable map -> build falls back to DEFAULT.
        let cfg = ReactRuntimeConfig::builder()
            .react_config(ReActAgentConfig::new())
            .background_completion(&serde_json::json!("not-a-map"))
            .build();
        use crate::duplexagent::react::background_completion_policy::ToolExposureMode;
        assert_eq!(
            cfg.background_completion_policy().tool_exposure_mode(),
            ToolExposureMode::None
        );
    }

    #[test]
    fn implements_query_formatter_source() {
        use crate::duplexagent::schema::background_completion_query_formatter_source::BackgroundCompletionQueryFormatterSource;
        let cfg = ReactRuntimeConfig::new(ReActAgentConfig::new(), "sys");
        // the trait method returns the same formatter as the direct accessor
        let via_trait: &dyn BackgroundCompletionQueryFormatter =
            BackgroundCompletionQueryFormatterSource::background_completion_query_formatter(&cfg);
        let via_direct = cfg.background_completion_query_formatter();
        // both default formatters produce the same output for a None payload
        assert_eq!(via_trait.format(None), via_direct.format(None));
    }
}
