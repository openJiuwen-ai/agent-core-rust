use super::types::SkillDescriptor;

/// Dependency-closure provider consumed by Phase 3 `merge_gate` to ensure
/// that tools required by a selected skill are also made visible.
/// Phase 1 only models the trait; Phase 3 calls it during gate application.
pub trait DependencyClosureProvider: Send + Sync {
    /// Returns tool names that must be visible when `skill` is activated
    /// (corresponding to `depends_on_tools`).
    fn tools_required_by_skill(&self, skill: &SkillDescriptor) -> Vec<String>;

    /// Extra tools to force-preserve when *any* cloud skill is activated.
    /// The local implementation returns empty; Phase 4's remote implementation
    /// returns `["run_subagent"]`.
    fn always_on_tools_for_cloud_skill(&self) -> Vec<String>;
}

/// Core-sdk default: relies solely on the skill's own `depends_on_tools`.
/// No network or remote capabilities.
pub struct LocalDependencyClosureProvider;

impl DependencyClosureProvider for LocalDependencyClosureProvider {
    fn tools_required_by_skill(&self, skill: &SkillDescriptor) -> Vec<String> {
        skill.depends_on_tools.clone()
    }

    fn always_on_tools_for_cloud_skill(&self) -> Vec<String> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::types::SkillScope;

    fn make_skill(deps: Vec<&str>) -> SkillDescriptor {
        SkillDescriptor {
            name: "test-skill".into(),
            description: "test".into(),
            when_to_use: None,
            triggers: vec![],
            runs_on: vec!["pc".into()],
            depends_on_tools: deps.into_iter().map(String::from).collect(),
            scope: SkillScope::Local,
            disable_model_invocation: false,
            source_hash: String::new(),
            manual_version: String::new(),
        }
    }

    #[test]
    fn should_return_skill_depends_on_tools() {
        let provider = LocalDependencyClosureProvider;
        let skill = make_skill(vec!["grep", "bash"]);
        let required = provider.tools_required_by_skill(&skill);
        assert_eq!(required, vec!["grep".to_string(), "bash".to_string()]);
    }

    #[test]
    fn should_return_empty_for_skill_without_deps() {
        let provider = LocalDependencyClosureProvider;
        let skill = make_skill(vec![]);
        assert!(provider.tools_required_by_skill(&skill).is_empty());
    }

    #[test]
    fn should_return_empty_cloud_skill_tools() {
        let provider = LocalDependencyClosureProvider;
        assert!(provider.always_on_tools_for_cloud_skill().is_empty());
    }
}
