//! Developer-tunable policy for background delegation completion react rounds.
//! Mirrors Java `BackgroundCompletionPolicy`. Only round capabilities are
//! configured here; context storage/read-path visibility are framework
//! conventions plus optional `AgentRail`s.

use std::collections::HashSet;

use serde_json::Value;

use crate::foundation::tool::ToolInfo;

pub const BACKGROUND_CONTEXT_PREFIX: &str = "background-";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolExposureMode {
    None,
    All,
    AllowList,
    DenyList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultDelivery {
    /// Publish final LLM text via `BackgroundDelegationResultPublisher`.
    AsyncSummary,
    /// Stream `AgentStreamEvent`s to the async sink.
    AsyncAgentEvents,
}

/// Where background-round UA/TA pairs checkpoint. Mirrors Java
/// `BackgroundCompletionPolicy.CommitTarget`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitTarget {
    IsolatedOnly,
    MainShared,
}

/// How MCP async-task *terminal* progress rounds behave. Mirrors Java
/// `BackgroundCompletionPolicy.McpTerminalMode`. Intermediate
/// `working`/`input_required` are always speak-only and ignore this mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpTerminalMode {
    /// Progress speak round: no tools, progress system prompt (legacy 4a).
    SpeakOnly,
    /// Reuse this policy's tool exposure / max iterations / BG system prompt /
    /// commit target (same as true background completion rounds).
    ContinueReact,
}

#[derive(Debug, Clone)]
pub struct BackgroundCompletionPolicy {
    tool_exposure_mode: ToolExposureMode,
    tool_allow_list: HashSet<String>,
    tool_deny_list: HashSet<String>,
    max_iterations: i32,
    result_delivery: ResultDelivery,
    commit_target: CommitTarget,
    mcp_terminal_mode: McpTerminalMode,
    /// When true, intermediate `working` MCP progress is not published to the
    /// DA speak-only React round. Mirrors Java `ignoreWorkingProgress`.
    ignore_working_progress: bool,
}

impl Default for BackgroundCompletionPolicy {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl BackgroundCompletionPolicy {
    pub fn builder() -> BackgroundCompletionPolicyBuilder {
        BackgroundCompletionPolicyBuilder::default()
    }

    /// Per-task isolated buffer id (`background-{taskId}`). Mirrors Java
    /// `resolveBackgroundContextId`.
    pub fn resolve_background_context_id(task_id: &str) -> String {
        if task_id.trim().is_empty() {
            format!("{BACKGROUND_CONTEXT_PREFIX}unknown")
        } else {
            format!("{BACKGROUND_CONTEXT_PREFIX}{task_id}")
        }
    }

    /// Mirror Java `isBackgroundContextId`.
    pub fn is_background_context_id(context_id: &str) -> bool {
        context_id.starts_with(BACKGROUND_CONTEXT_PREFIX)
    }

    pub fn tool_exposure_mode(&self) -> ToolExposureMode {
        self.tool_exposure_mode
    }
    pub fn tool_allow_list(&self) -> &HashSet<String> {
        &self.tool_allow_list
    }
    pub fn tool_deny_list(&self) -> &HashSet<String> {
        &self.tool_deny_list
    }
    pub fn max_iterations(&self) -> i32 {
        self.max_iterations
    }
    pub fn result_delivery(&self) -> ResultDelivery {
        self.result_delivery
    }

    /// Mirror Java `allowsToolExecution`.
    pub fn commit_target(&self) -> CommitTarget {
        self.commit_target
    }
    /// Mirror Java `writesToMainShared()`.
    pub fn writes_to_main_shared(&self) -> bool {
        self.commit_target == CommitTarget::MainShared
    }
    pub fn allows_tool_execution(&self) -> bool {
        self.tool_exposure_mode != ToolExposureMode::None
    }

    /// How MCP async-task terminal progress rounds behave. Mirrors Java
    /// `getMcpTerminalMode`.
    pub fn mcp_terminal_mode(&self) -> McpTerminalMode {
        self.mcp_terminal_mode
    }

    /// True when MCP terminal progress rounds should continue React with this
    /// policy. Mirrors Java `continuesReactOnMcpTerminal`.
    pub fn continues_react_on_mcp_terminal(&self) -> bool {
        self.mcp_terminal_mode == McpTerminalMode::ContinueReact
    }

    /// True when intermediate `working` MCP progress should be dropped (no
    /// LLM / context / A2A settle). Mirrors Java `ignoresWorkingProgress`.
    pub fn ignores_working_progress(&self) -> bool {
        self.ignore_working_progress
    }

    /// Mirror Java `resolveTools`.
    pub fn resolve_tools(&self, all_tools: &[ToolInfo]) -> Vec<ToolInfo> {
        if all_tools.is_empty() || self.tool_exposure_mode == ToolExposureMode::None {
            return Vec::new();
        }
        if self.tool_exposure_mode == ToolExposureMode::All {
            return all_tools.to_vec();
        }
        all_tools
            .iter()
            .filter(|tool| {
                let name = tool.name.as_str();
                match self.tool_exposure_mode {
                    ToolExposureMode::AllowList => matches_any(name, &self.tool_allow_list),
                    ToolExposureMode::DenyList => !matches_any(name, &self.tool_deny_list),
                    _ => false,
                }
            })
            .cloned()
            .collect()
    }

    /// Deserialize from a config map. Mirrors Java `fromMap`. Returns `None`
    /// when `raw` is not a JSON object.
    ///
    /// Accepts both shapes:
    /// - nested agent-JSON / `fromMap`: `{ "tool_exposure": { "mode", "tools" }, ... }`
    /// - flat Jackson POJO (legacy JNI blob): `{ "tool_exposure_mode", "tool_allow_list", ... }`
    pub fn from_map(raw: &Value) -> Option<Self> {
        let map = raw.as_object()?;
        let mut builder = Self::builder();
        if let Some(exposure) = map.get("tool_exposure").and_then(|v| v.as_object()) {
            builder = parse_tool_exposure(builder, exposure);
        } else if map.contains_key("tool_exposure_mode")
            || map.contains_key("tool_allow_list")
            || map.contains_key("tool_deny_list")
        {
            builder = parse_flat_tool_exposure(builder, map);
        }
        if let Some(max_iter) = map.get("max_iterations") {
            // Java `Number.intValue()` truncates floats (3.7 -> 3); a
            // non-number falls back to `Integer.parseInt(String.valueOf(...))`.
            if let Some(n) = max_iter.as_i64() {
                builder = builder.max_iterations(n as i32);
            } else if let Some(f) = max_iter.as_f64() {
                builder = builder.max_iterations(f as i32);
            } else if let Some(s) = max_iter.as_str() {
                if let Ok(n) = s.parse::<i32>() {
                    builder = builder.max_iterations(n);
                }
            }
        }
        let delivery = map
            .get("result_delivery")
            .and_then(|v| v.as_str())
            .map(parse_result_delivery)
            .unwrap_or(ResultDelivery::AsyncSummary);
        let commit_target = map
            .get("commit_target")
            .and_then(|v| v.as_str())
            .map(parse_commit_target)
            .unwrap_or(CommitTarget::IsolatedOnly);
        let mcp_terminal_mode = map
            .get("mcp_terminal_mode")
            .and_then(|v| v.as_str())
            .map(parse_mcp_terminal_mode)
            .unwrap_or(McpTerminalMode::SpeakOnly);
        // Java: `Boolean` -> bool, else `Boolean.parseBoolean(String.valueOf)`
        // (case-insensitive `true`, not trimmed).
        let ignore_working_progress = match map.get("ignore_working_progress") {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => s.eq_ignore_ascii_case("true"),
            _ => false,
        };
        Some(
            builder
                .result_delivery(delivery)
                .commit_target(commit_target)
                .mcp_terminal_mode(mcp_terminal_mode)
                .ignore_working_progress(ignore_working_progress)
                .build(),
        )
    }
}

fn parse_tool_exposure(
    mut builder: BackgroundCompletionPolicyBuilder,
    exposure: &serde_json::Map<String, Value>,
) -> BackgroundCompletionPolicyBuilder {
    let Some(mode_raw) = exposure.get("mode").and_then(|v| v.as_str()) else {
        return builder;
    };
    let mode = parse_tool_exposure_mode(mode_raw);
    builder = builder.tool_exposure_mode(mode);
    if let Some(tools) = exposure.get("tools").and_then(|v| v.as_array()) {
        let names = string_list_from_value_array(tools);
        match mode {
            ToolExposureMode::AllowList => builder = builder.tool_allow_list(names),
            ToolExposureMode::DenyList => builder = builder.tool_deny_list(names),
            _ => {}
        }
    }
    builder
}

/// Flat POJO shape produced by Jackson `SNAKE_MAPPER.convertValue(BackgroundCompletionPolicy)`.
fn parse_flat_tool_exposure(
    mut builder: BackgroundCompletionPolicyBuilder,
    map: &serde_json::Map<String, Value>,
) -> BackgroundCompletionPolicyBuilder {
    let Some(mode_raw) = map.get("tool_exposure_mode").and_then(|v| v.as_str()) else {
        return builder;
    };
    let mode = parse_tool_exposure_mode(mode_raw);
    builder = builder.tool_exposure_mode(mode);
    match mode {
        ToolExposureMode::AllowList => {
            if let Some(tools) = map.get("tool_allow_list").and_then(|v| v.as_array()) {
                builder = builder.tool_allow_list(string_list_from_value_array(tools));
            }
        }
        ToolExposureMode::DenyList => {
            if let Some(tools) = map.get("tool_deny_list").and_then(|v| v.as_array()) {
                builder = builder.tool_deny_list(string_list_from_value_array(tools));
            }
        }
        _ => {}
    }
    builder
}

/// Java `fromExposureMap`: `String.valueOf(item).trim()`, empty dropped —
/// scalar items (strings / numbers / bools) stringify like Java.
fn string_list_from_value_array(tools: &[Value]) -> Vec<String> {
    tools
        .iter()
        .filter_map(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_tool_exposure_mode(raw: &str) -> ToolExposureMode {
    match raw.to_lowercase().as_str() {
        "all" => ToolExposureMode::All,
        "allow_list" => ToolExposureMode::AllowList,
        "deny_list" => ToolExposureMode::DenyList,
        _ => ToolExposureMode::None,
    }
}

fn parse_commit_target(raw: &str) -> CommitTarget {
    match raw.trim().to_uppercase().as_str() {
        "MAIN_SHARED" => CommitTarget::MainShared,
        _ => CommitTarget::IsolatedOnly,
    }
}

fn parse_mcp_terminal_mode(raw: &str) -> McpTerminalMode {
    match raw.trim().to_ascii_uppercase().as_str() {
        "CONTINUE_REACT" => McpTerminalMode::ContinueReact,
        _ => McpTerminalMode::SpeakOnly,
    }
}

fn parse_result_delivery(raw: &str) -> ResultDelivery {
    match raw.trim().to_uppercase().as_str() {
        "ASYNC_AGENT_EVENTS" => ResultDelivery::AsyncAgentEvents,
        _ => ResultDelivery::AsyncSummary,
    }
}

fn matches_any(tool_name: &str, candidates: &HashSet<String>) -> bool {
    candidates.iter().any(|c| c.eq_ignore_ascii_case(tool_name))
}

fn copy_names(names: Vec<String>) -> HashSet<String> {
    let mut set = HashSet::new();
    for name in names {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            set.insert(trimmed.to_string());
        }
    }
    set
}

pub struct BackgroundCompletionPolicyBuilder {
    tool_exposure_mode: ToolExposureMode,
    tool_allow_list: Vec<String>,
    tool_deny_list: Vec<String>,
    max_iterations: i32,
    result_delivery: ResultDelivery,
    commit_target: CommitTarget,
    mcp_terminal_mode: McpTerminalMode,
    ignore_working_progress: bool,
}

impl Default for BackgroundCompletionPolicyBuilder {
    fn default() -> Self {
        Self {
            tool_exposure_mode: ToolExposureMode::None,
            tool_allow_list: Vec::new(),
            tool_deny_list: Vec::new(),
            max_iterations: 1,
            result_delivery: ResultDelivery::AsyncSummary,
            commit_target: CommitTarget::IsolatedOnly,
            mcp_terminal_mode: McpTerminalMode::SpeakOnly,
            ignore_working_progress: false,
        }
    }
}

impl BackgroundCompletionPolicyBuilder {
    pub fn tool_exposure_mode(mut self, mode: ToolExposureMode) -> Self {
        self.tool_exposure_mode = mode;
        self
    }
    pub fn tool_allow_list(mut self, list: Vec<String>) -> Self {
        self.tool_allow_list = list;
        self
    }
    pub fn tool_deny_list(mut self, list: Vec<String>) -> Self {
        self.tool_deny_list = list;
        self
    }
    pub fn max_iterations(mut self, n: i32) -> Self {
        self.max_iterations = n;
        self
    }
    pub fn result_delivery(mut self, delivery: ResultDelivery) -> Self {
        self.result_delivery = delivery;
        self
    }
    pub fn commit_target(mut self, target: CommitTarget) -> Self {
        self.commit_target = target;
        self
    }
    pub fn mcp_terminal_mode(mut self, mode: McpTerminalMode) -> Self {
        self.mcp_terminal_mode = mode;
        self
    }
    pub fn ignore_working_progress(mut self, flag: bool) -> Self {
        self.ignore_working_progress = flag;
        self
    }
    pub fn build(self) -> BackgroundCompletionPolicy {
        BackgroundCompletionPolicy {
            tool_exposure_mode: self.tool_exposure_mode,
            tool_allow_list: copy_names(self.tool_allow_list),
            tool_deny_list: copy_names(self.tool_deny_list),
            max_iterations: if self.max_iterations > 0 {
                self.max_iterations
            } else {
                1
            },
            result_delivery: self.result_delivery,
            commit_target: self.commit_target,
            mcp_terminal_mode: self.mcp_terminal_mode,
            ignore_working_progress: self.ignore_working_progress,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(name: &str) -> ToolInfo {
        ToolInfo::new(name, "", json!({}))
    }

    #[test]
    fn default_is_none_no_tools() {
        let p = BackgroundCompletionPolicy::default();
        assert_eq!(p.tool_exposure_mode(), ToolExposureMode::None);
        assert!(!p.allows_tool_execution());
        assert!(p.resolve_tools(&[tool("a"), tool("b")]).is_empty());
        assert_eq!(p.max_iterations(), 1);
        assert_eq!(p.result_delivery(), ResultDelivery::AsyncSummary);
        assert_eq!(p.commit_target(), CommitTarget::IsolatedOnly);
    }

    #[test]
    fn commit_target_defaults_isolated_only() {
        let p = BackgroundCompletionPolicy::builder().build();
        assert_eq!(p.commit_target(), CommitTarget::IsolatedOnly);
        assert!(!p.writes_to_main_shared());
    }

    #[test]
    fn builder_commit_target_main_shared() {
        let p = BackgroundCompletionPolicy::builder()
            .commit_target(CommitTarget::MainShared)
            .build();
        assert_eq!(p.commit_target(), CommitTarget::MainShared);
        assert!(p.writes_to_main_shared());
    }

    #[test]
    fn from_map_parses_commit_target() {
        let raw = json!({
            "result_delivery": "async_summary",
            "commit_target": "main_shared"
        });
        let p = BackgroundCompletionPolicy::from_map(&raw).unwrap();
        assert_eq!(p.commit_target(), CommitTarget::MainShared);
        assert!(p.writes_to_main_shared());
    }

    #[test]
    fn from_map_unknown_commit_target_falls_back_isolated() {
        // Mirrors Java parseEnum: unknown/missing -> default ISOLATED_ONLY.
        let raw = json!({
            "commit_target": "bogus"
        });
        let p = BackgroundCompletionPolicy::from_map(&raw).unwrap();
        assert_eq!(p.commit_target(), CommitTarget::IsolatedOnly);
    }

    #[test]
    fn allow_list_filters_case_insensitive() {
        let p = BackgroundCompletionPolicy::builder()
            .tool_exposure_mode(ToolExposureMode::AllowList)
            .tool_allow_list(vec!["alpha".to_string(), "BETA".to_string()])
            .build();
        let tools = vec![tool("alpha"), tool("beta"), tool("gamma")];
        let resolved = p.resolve_tools(&tools);
        let names: Vec<&str> = resolved.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "beta"]);
    }

    #[test]
    fn deny_list_filters() {
        let p = BackgroundCompletionPolicy::builder()
            .tool_exposure_mode(ToolExposureMode::DenyList)
            .tool_deny_list(vec!["gamma".to_string()])
            .build();
        let tools = vec![tool("alpha"), tool("gamma")];
        let resolved = p.resolve_tools(&tools);
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].name, "alpha");
    }

    #[test]
    fn all_returns_copy() {
        let p = BackgroundCompletionPolicy::builder()
            .tool_exposure_mode(ToolExposureMode::All)
            .build();
        let tools = vec![tool("a"), tool("b")];
        assert_eq!(p.resolve_tools(&tools).len(), 2);
    }

    #[test]
    fn background_context_id_helpers() {
        assert_eq!(
            BackgroundCompletionPolicy::resolve_background_context_id("t1"),
            "background-t1"
        );
        assert_eq!(
            BackgroundCompletionPolicy::resolve_background_context_id("  "),
            "background-unknown"
        );
        assert!(BackgroundCompletionPolicy::is_background_context_id(
            "background-t1"
        ));
        assert!(!BackgroundCompletionPolicy::is_background_context_id("t1"));
    }

    #[test]
    fn from_map_parses() {
        let raw = json!({
            "tool_exposure": { "mode": "allow_list", "tools": ["alpha", "  ", "beta"] },
            "max_iterations": "3",
            "result_delivery": "async_agent_events"
        });
        let p = BackgroundCompletionPolicy::from_map(&raw).unwrap();
        assert_eq!(p.tool_exposure_mode(), ToolExposureMode::AllowList);
        assert_eq!(p.max_iterations(), 3);
        assert_eq!(p.result_delivery(), ResultDelivery::AsyncAgentEvents);
        let tools = vec![tool("alpha"), tool("gamma")];
        assert_eq!(p.resolve_tools(&tools).len(), 1);
    }

    #[test]
    fn from_map_non_object_returns_none() {
        assert!(BackgroundCompletionPolicy::from_map(&json!("x")).is_none());
        assert!(BackgroundCompletionPolicy::from_map(&json!(null)).is_none());
    }

    #[test]
    fn from_map_accepts_flat_pojo_shape() {
        let raw = json!({
            "tool_exposure_mode": "ALLOW_LIST",
            "tool_allow_list": ["record_delegation_result"],
            "tool_deny_list": [],
            "max_iterations": 3,
            "result_delivery": "ASYNC_SUMMARY"
        });
        let p = BackgroundCompletionPolicy::from_map(&raw).unwrap();
        assert_eq!(p.tool_exposure_mode(), ToolExposureMode::AllowList);
        assert_eq!(p.max_iterations(), 3);
        assert_eq!(p.result_delivery(), ResultDelivery::AsyncSummary);
        assert!(p.allows_tool_execution());
        let tools = vec![tool("record_delegation_result"), tool("navi-agent")];
        assert_eq!(p.resolve_tools(&tools).len(), 1);
    }
}
