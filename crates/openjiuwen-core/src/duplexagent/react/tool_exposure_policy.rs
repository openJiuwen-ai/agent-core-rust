//! Independent tool-table filter for a React round (FG or BG). Mirrors Java
//! `com.openjiuwen.core.duplexagent.react.ToolExposurePolicy`.

use std::collections::HashSet;

use crate::foundation::tool::tool_info::ToolInfo;

/// Mirror Java `ToolExposurePolicy.Mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolExposureMode {
    None,
    All,
    AllowList,
    DenyList,
}

impl Default for ToolExposureMode {
    fn default() -> Self {
        ToolExposureMode::None
    }
}

/// Foreground/background tool-table resolver. Mirrors Java `ToolExposurePolicy`.
#[derive(Debug, Clone, Default)]
pub struct ToolExposurePolicy {
    mode: ToolExposureMode,
    allow_list: HashSet<String>,
    deny_list: HashSet<String>,
}

impl ToolExposurePolicy {
    /// Show every registered tool (typical FG default when nothing is configured).
    pub fn all() -> Self {
        Self {
            mode: ToolExposureMode::All,
            ..Self::default()
        }
    }

    /// Expose no tools. Mirrors Java `ToolExposurePolicy.NONE`.
    pub fn none() -> Self {
        Self::default()
    }

    /// Deny-list policy over the given names. Mirrors Java
    /// `ToolExposurePolicy.denyListOf(Collection<String>)`.
    pub fn deny_list_of(names: Vec<String>) -> Self {
        Self {
            mode: ToolExposureMode::DenyList,
            deny_list: copy_names(names),
            ..Self::default()
        }
    }

    pub fn mode(&self) -> ToolExposureMode {
        self.mode
    }

    /// Mirror Java `getAllowList`.
    pub fn allow_list(&self) -> &HashSet<String> {
        &self.allow_list
    }

    /// Mirror Java `getDenyList`.
    pub fn deny_list(&self) -> &HashSet<String> {
        &self.deny_list
    }

    /// Mirror Java `allowsToolExecution`.
    pub fn allows_tool_execution(&self) -> bool {
        self.mode != ToolExposureMode::None
    }

    /// Mirror Java `ToolExposurePolicy.resolveTools(List)`.
    pub fn resolve_tools(&self, all_tools: &[ToolInfo]) -> Vec<ToolInfo> {
        if all_tools.is_empty() || self.mode == ToolExposureMode::None {
            return Vec::new();
        }
        if self.mode == ToolExposureMode::All {
            return all_tools.to_vec();
        }
        let mut resolved = Vec::new();
        for tool in all_tools {
            let name = tool.name.as_str();
            match self.mode {
                ToolExposureMode::AllowList => {
                    if matches_any(name, &self.allow_list) {
                        resolved.push(tool.clone());
                    }
                }
                ToolExposureMode::DenyList => {
                    if !matches_any(name, &self.deny_list) {
                        resolved.push(tool.clone());
                    }
                }
                ToolExposureMode::None | ToolExposureMode::All => {}
            }
        }
        resolved
    }

    /// Compat seed: former FG path hid BG `ALLOW_LIST` tools via
    /// `excludeBackgroundOnlyTools`. Seed a DENY_LIST once when FG is not
    /// configured explicitly, so RoundPolicy reads only FG policy and never
    /// couples to BG at resolve time.
    pub fn legacy_hide_background_allow_list(
        background: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
    ) -> Self {
        use crate::duplexagent::react::background_completion_policy::ToolExposureMode as BgMode;
        if background.tool_exposure_mode() != BgMode::AllowList
            || background.tool_allow_list().is_empty()
        {
            return Self::all();
        }
        Self {
            mode: ToolExposureMode::DenyList,
            deny_list: background.tool_allow_list().iter().cloned().collect(),
            allow_list: HashSet::new(),
        }
    }

    /// Mirror Java `ToolExposurePolicy.fromMap` (accepts the
    /// `{ "mode": ..., "tools": [...] }` block).
    pub fn from_map(raw: &serde_json::Value) -> Option<Self> {
        let map = raw.as_object()?;
        let exposure = map.get("tool_exposure").and_then(|v| v.as_object());
        let src = exposure.unwrap_or(map);
        let mode_raw = src.get("mode").and_then(|v| v.as_str())?;
        let mode = match mode_raw.to_ascii_lowercase().as_str() {
            "all" => ToolExposureMode::All,
            "allow_list" => ToolExposureMode::AllowList,
            "deny_list" => ToolExposureMode::DenyList,
            _ => ToolExposureMode::None,
        };
        let tools = src
            .get("tools")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::trim))
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut policy = Self {
            mode,
            ..Self::default()
        };
        match mode {
            ToolExposureMode::AllowList => policy.allow_list = tools.into_iter().collect(),
            ToolExposureMode::DenyList => policy.deny_list = tools.into_iter().collect(),
            _ => {}
        }
        Some(policy)
    }
}

fn matches_any(name: &str, candidates: &HashSet<String>) -> bool {
    candidates.iter().any(|c| c.eq_ignore_ascii_case(name))
}

/// Copies + trims + drops blanks — mirrors Java `copyNames`.
fn copy_names(names: Vec<String>) -> HashSet<String> {
    names
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(name: &str) -> ToolInfo {
        ToolInfo::new(name, "", json!({}))
    }

    #[test]
    fn all_policy_keeps_all_tools() {
        let p = ToolExposurePolicy::all();
        assert_eq!(p.resolve_tools(&[tool("a"), tool("b")]).len(), 2);
    }

    #[test]
    fn allow_list_filters() {
        let p = ToolExposurePolicy {
            mode: ToolExposureMode::AllowList,
            allow_list: ["search".to_string()].into_iter().collect(),
            deny_list: HashSet::new(),
        };
        let r = p.resolve_tools(&[tool("search"), tool("navi")]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].name, "search");
    }

    #[test]
    fn deny_list_filters() {
        let p = ToolExposurePolicy {
            mode: ToolExposureMode::DenyList,
            allow_list: HashSet::new(),
            deny_list: ["navi".to_string()].into_iter().collect(),
        };
        let r = p.resolve_tools(&[tool("search"), tool("navi")]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].name, "search");
    }

    #[test]
    fn from_map_reads_exposure_block() {
        let p = ToolExposurePolicy::from_map(
            &json!({"tool_exposure": {"mode": "allow_list", "tools": ["search"]}}),
        )
        .unwrap();
        assert_eq!(p.mode(), ToolExposureMode::AllowList);
    }

    #[test]
    fn none_exposes_no_tools() {
        let p = ToolExposurePolicy::none();
        assert_eq!(p.mode(), ToolExposureMode::None);
        assert!(!p.allows_tool_execution());
        assert!(p.resolve_tools(&[tool("a")]).is_empty());
    }

    #[test]
    fn all_allows_tool_execution() {
        let p = ToolExposurePolicy::all();
        assert!(p.allows_tool_execution());
        assert_eq!(p.resolve_tools(&[tool("a")]).len(), 1);
    }

    #[test]
    fn deny_list_of_builds_deny_policy() {
        let p = ToolExposurePolicy::deny_list_of(vec!["  navi  ".to_string(), "".to_string()]);
        assert_eq!(p.mode(), ToolExposureMode::DenyList);
        assert!(p.deny_list().contains("navi"));
        // blank names dropped (mirrors Java copyNames)
        assert_eq!(p.deny_list().len(), 1);
    }

    #[test]
    fn accessors_expose_lists() {
        let p = ToolExposurePolicy::deny_list_of(vec!["navi".to_string()]);
        assert!(p.deny_list().contains("navi"));
        assert!(p.allow_list().is_empty());
    }
}
