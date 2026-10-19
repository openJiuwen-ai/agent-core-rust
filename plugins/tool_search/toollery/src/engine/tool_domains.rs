//! Minimal `ToolDomains` definition local to `plugins/jiuwen_core/toollery`.
//!
//! Mirrors the 8 semantic flags of the host SDK's
//! `crate::options::ToolDomains` (basic_tool / grep / bash / web / device /
//! cron / skills / agent), but is **independent** of `agent-framework` and
//! `taichu-core-sdk-legacy`, keeping `plugins/jiuwen_core/toollery` a leaf crate.
//!
//! Callers that already speak a richer `ToolDomains` flavour are expected
//! to project it down to this 8-field view at the FFI boundary; see
//! `tool-search host bridge` for
//! the active-SDK conversion (subagent ∧ agent collapse, app_controller
//! intentionally dropped).

/// Whitelist of built-in tool *domains* exposed to a given session.
///
/// `Default::default()` is **deny-all** (`none()`), unlike the deprecated
/// SDK's `Default == all()`. This makes "forgot to wire the profile"
/// fail-closed in the leaf crate.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ToolDomains {
    /// `read`, `write`, `edit`, `find`, `ls`.
    pub basic_tool: bool,
    /// `grep` content search.
    pub grep: bool,
    /// `bash` shell.
    pub bash: bool,
    /// `web_search`, `web_fetch`, `image_fetch`.
    pub web: bool,
    /// Device tools: `exec_cli`, `exec_ts_code`, `exec_ts_script`, etc.
    pub device: bool,
    /// `cron` scheduler.
    pub cron: bool,
    /// Skill helpers: `SkillLoad`, `load_skill`, `load_skills`, ...
    pub skills: bool,
    /// `run_subagent` and remote-agent helpers.
    pub agent: bool,
}

impl ToolDomains {
    /// All 8 domains enabled (desktop / cloud baseline).
    pub fn all() -> Self {
        Self {
            basic_tool: true,
            grep: true,
            bash: true,
            web: true,
            device: true,
            cron: true,
            skills: true,
            agent: true,
        }
    }

    /// Deny-all (same as `Default`).
    pub fn none() -> Self {
        Self::default()
    }

    /// Mobile-appropriate baseline: file tools + web + device + cron +
    /// skills + agent, but **no `grep` and no `bash`**. Matches the
    /// host SDK's `mobile()` exactly so that pipeline tests
    /// migrating from there keep working.
    pub fn mobile() -> Self {
        Self {
            basic_tool: true,
            grep: false,
            bash: false,
            web: true,
            device: true,
            cron: true,
            skills: true,
            agent: true,
        }
    }

    /// Cloud-appropriate baseline: everything except device tools and
    /// cron (no on-device runtime in cloud workspaces).
    pub fn cloud() -> Self {
        Self {
            basic_tool: true,
            grep: true,
            bash: true,
            web: true,
            device: false,
            cron: false,
            skills: true,
            agent: true,
        }
    }

    /// True iff `self` and `other` have at least one enabled domain in
    /// common. Used by hub layers when intersecting profile-derived
    /// domains with skill-derived domain hints.
    pub fn intersects(&self, other: &Self) -> bool {
        (self.basic_tool && other.basic_tool)
            || (self.grep && other.grep)
            || (self.bash && other.bash)
            || (self.web && other.web)
            || (self.device && other.device)
            || (self.cron && other.cron)
            || (self.skills && other.skills)
            || (self.agent && other.agent)
    }

    /// Whether the given tool name is currently allowed.
    ///
    /// Implementation delegates to [`tool_domain_for_name`] so that the
    /// underlying name → domain mapping is the single source of truth.
    /// **Whitelist semantics**: tools not listed in the helper return
    /// `None`, which collapses to `false` here. This is by design: a new
    /// tool shipped without an explicit `tool_domain_for_name` arm is
    /// treated as denied so that mobile-profile sessions cannot be
    /// silently bypassed.
    ///
    /// See `test_all_rawfile_manual_tool_names_are_explicitly_mapped`
    /// for the regression guard that all rawfile-shipped manuals stay
    /// classified.
    pub fn allows_tool(&self, name: &str) -> bool {
        match tool_domain_for_name(name) {
            Some(ToolDomainKind::BasicTool) => self.basic_tool,
            Some(ToolDomainKind::Grep) => self.grep,
            Some(ToolDomainKind::Bash) => self.bash,
            Some(ToolDomainKind::Web) => self.web,
            Some(ToolDomainKind::Device) => self.device,
            Some(ToolDomainKind::Cron) => self.cron,
            Some(ToolDomainKind::Skills) => self.skills,
            Some(ToolDomainKind::Agent) => self.agent,
            None => false,
        }
    }

}

/// Coarse classification of a tool by domain. `None` (returned by
/// [`tool_domain_for_name`]) means "explicitly unknown to toollery", and
/// is what powers the whitelist semantics in [`ToolDomains::allows_tool`].
///
/// **Why no `Unknown` variant**: callers (and the regression test
/// `test_all_rawfile_manual_tool_names_are_explicitly_mapped`) need to
/// distinguish *"explicitly mapped to a domain that happens to be
/// disabled in the current profile"* from *"never classified"*. Using
/// `Option<ToolDomainKind>` rather than a `Kind::Unknown` variant makes
/// `is_some()` the single, unambiguous coverage check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolDomainKind {
    BasicTool,
    Grep,
    Bash,
    Web,
    Device,
    Cron,
    Skills,
    Agent,
}

/// Single source of truth for the tool-name → domain mapping. Both
/// [`ToolDomains::allows_tool`] and the rawfile-coverage regression test
/// build on top of this helper so the table cannot drift between the two.
///
/// The list mirrors the active-SDK match in
/// `core/agent-framework/src/tool_domains.rs` (lines 113-135 at the time
/// of writing) restricted to the subset of tools that have offline
/// manuals shipped with HAP rawfile resources.
///
/// **`app_controller` is intentionally absent.** v1 rawfile manuals do
/// not include an `app_controller` descriptor, so adding a match arm
/// here would conflict with `active_to_toollery_domains` (which also
/// declines to project `app_controller` onto any toollery field). When a
/// future rawfile bundle ships `app_controller`, extend both
/// [`ToolDomainKind`] and [`ToolDomains`] together.
pub fn tool_domain_for_name(name: &str) -> Option<ToolDomainKind> {
    use ToolDomainKind::*;
    match name {
        "read" | "write" | "edit" | "find" | "ls" => Some(BasicTool),
        "grep" => Some(Grep),
        "bash" => Some(Bash),
        "web_search" | "web_fetch" | "image_fetch" => Some(Web),
        "exec_cli"
        | "exec_jiuwen_tool"
        | "exec_os_api"
        | "exec_ts_code"
        | "exec_ts_script" => Some(Device),
        "cron" => Some(Cron),
        "SkillLoad" | "load_skill" | "load_skills" | "load_skills_from_dir" | "format_skills_for_prompt" => {
            Some(Skills)
        }
        "run_subagent"
        | "discover_remote_agents"
        | "push_local_files_to_remote_device"
        | "pull_remote_files_to_local_device"
        | "task_list"
        | "task_output"
        | "task_stop" => Some(Agent),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_deny_all() {
        let d = ToolDomains::default();
        assert!(!d.basic_tool);
        assert!(!d.grep);
        assert!(!d.bash);
        assert!(!d.web);
        assert!(!d.device);
        assert!(!d.cron);
        assert!(!d.skills);
        assert!(!d.agent);
    }

    #[test]
    fn all_enables_every_field() {
        let d = ToolDomains::all();
        assert!(d.basic_tool && d.grep && d.bash && d.web);
        assert!(d.device && d.cron && d.skills && d.agent);
    }

    #[test]
    fn mobile_disables_grep_and_bash() {
        let d = ToolDomains::mobile();
        assert!(d.basic_tool);
        assert!(!d.grep, "mobile must hide grep");
        assert!(!d.bash, "mobile must hide bash");
        assert!(d.web && d.device && d.cron && d.skills && d.agent);
    }

    #[test]
    fn cloud_drops_device_and_cron() {
        let d = ToolDomains::cloud();
        assert!(d.basic_tool && d.grep && d.bash && d.web);
        assert!(!d.device, "cloud must not expose device tools");
        assert!(!d.cron, "cloud must not expose cron");
        assert!(d.skills && d.agent);
    }

    #[test]
    fn allows_tool_grep_follows_profile() {
        assert!(ToolDomains::all().allows_tool("grep"));
        assert!(!ToolDomains::mobile().allows_tool("grep"));
        assert!(ToolDomains::cloud().allows_tool("grep"));
    }

    #[test]
    fn allows_tool_bash_follows_profile() {
        assert!(ToolDomains::all().allows_tool("bash"));
        assert!(!ToolDomains::mobile().allows_tool("bash"));
    }

    #[test]
    fn unknown_tool_is_denied_under_all() {
        assert!(
            !ToolDomains::all().allows_tool("totally_made_up_tool"),
            "whitelist semantics: unknown tools must be denied even under all()"
        );
    }

    #[test]
    fn unknown_tool_returns_none_from_helper() {
        assert!(tool_domain_for_name("totally_made_up_tool").is_none());
        assert!(tool_domain_for_name("app_controller").is_none(),
            "app_controller is intentionally unmapped (v1 rawfile carries no manual)");
    }

    #[test]
    fn helper_classifies_known_tools_explicitly() {
        assert_eq!(tool_domain_for_name("grep"), Some(ToolDomainKind::Grep));
        assert_eq!(tool_domain_for_name("bash"), Some(ToolDomainKind::Bash));
        assert_eq!(
            tool_domain_for_name("web_search"),
            Some(ToolDomainKind::Web)
        );
        assert_eq!(
            tool_domain_for_name("exec_cli"),
            Some(ToolDomainKind::Device)
        );
        assert_eq!(
            tool_domain_for_name("SkillLoad"),
            Some(ToolDomainKind::Skills)
        );
        assert_eq!(
            tool_domain_for_name("load_skill"),
            Some(ToolDomainKind::Skills)
        );
        assert_eq!(
            tool_domain_for_name("run_subagent"),
            Some(ToolDomainKind::Agent)
        );
    }

    #[test]
    fn intersects_detects_shared_domain() {
        let mobile = ToolDomains::mobile();
        let cloud = ToolDomains::cloud();
        assert!(mobile.intersects(&cloud), "both share basic_tool/web/skills/agent");
        assert!(!ToolDomains::none().intersects(&ToolDomains::none()));
    }

    /// Regression guard for the rawfile manual coverage. Implementation
    /// in `runtime.rs::tests` walks the actual filesystem; this lighter
    /// variant just makes sure the helper is the load-bearing API and
    /// not bypassed by a parallel match table elsewhere.
    #[test]
    fn helper_covers_every_tool_referenced_by_default_rawfile_manuals() {
        for name in ["grep", "bash", "web_search", "SkillLoad", "exec_cli"] {
            assert!(
                tool_domain_for_name(name).is_some(),
                "rawfile-shipped tool {name} must be classified by tool_domain_for_name",
            );
        }
    }
}
