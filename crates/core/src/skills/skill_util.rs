//! `SkillUtil`：`SkillManager` + `RemoteSkillUtil` 的高层门面（含 `get_skill_prompt`）。

use crate::skills::{GitHubError, GitHubTree, RemoteSkillUtil, SkillManager};

// ---------------------------------------------------------------------------
// SkillUtil
// ---------------------------------------------------------------------------

/// High-level utility combining `SkillManager` + `RemoteSkillUtil`.
///
/// Java `com.openjiuwen.core.singleagent.skills.SkillUtil`. The java
/// `registerSkills(Object skillPath, BaseAgent agent)` body ignores `agent`
/// and only unwraps `skillPath` (`String`/`List<String>`); the Rust port takes
/// a `&Value` path holder (string or array of strings) and drops the unused
/// agent param.
pub struct SkillUtil {
    skill_manager: SkillManager,
    remote_skill_util: RemoteSkillUtil,
}

const SKILL_PROMPT_CONTENT: &str = "\nTo help you better complete tasks, the following skill knowledge is equipped:\n{}\nYou can use the readFile tool to read the corresponding SKILL.md file to obtain the relevant skill.\n";

impl SkillUtil {
    pub fn new(sys_operation_id: impl Into<String>) -> Self {
        let sysop = sys_operation_id.into();
        Self {
            skill_manager: SkillManager::new(sysop.clone()),
            remote_skill_util: RemoteSkillUtil::new(sysop),
        }
    }

    pub fn set_sys_operation_id(&mut self, sys_operation_id: impl Into<String>) {
        let sysop = sys_operation_id.into();
        self.skill_manager.set_sys_operation_id(sysop.clone());
        self.remote_skill_util.set_sys_operation_id(sysop);
    }

    pub fn skill_manager(&self) -> &SkillManager {
        &self.skill_manager
    }
    pub fn skill_manager_mut(&mut self) -> &mut SkillManager {
        &mut self.skill_manager
    }
    pub fn remote_skill_util(&self) -> &RemoteSkillUtil {
        &self.remote_skill_util
    }

    /// Register skills from a path holder. `skill_path` may be a JSON string or
    /// an array of strings (java `Object` instanceof `String`/`List`).
    /// The java `agent` param is dropped (unused in the body).
    pub fn register_skills(&mut self, skill_path: &serde_json::Value) {
        if let Some(path) = skill_path.as_str() {
            self.skill_manager.register(path, None, false);
        } else if let Some(arr) = skill_path.as_array() {
            for item in arr {
                if let Some(s) = item.as_str() {
                    self.skill_manager.register(s, None, false);
                }
            }
        }
    }

    /// Register remote skills from GitHub. Mirrors java
    /// `registerRemoteSkills`.
    pub async fn register_remote_skills(
        &mut self,
        skills_dir: &str,
        github_tree: &GitHubTree,
        token: Option<&str>,
    ) -> Result<Vec<String>, GitHubError> {
        self.remote_skill_util
            .upload_skill_from_github(github_tree, skills_dir, token)
            .await
    }

    /// Check if any skills are registered.
    pub fn has_skill(&self) -> bool {
        self.skill_manager.count() > 0
    }

    /// Generate a formatted prompt string describing all registered skills.
    /// Mirrors java `getSkillPrompt`.
    pub fn get_skill_prompt(&self) -> String {
        let system_prompt = "You are an agent equipped with various skills to solve problems.\n\
            Before attempting any task, read the relevant skill document (SKILL.md) \
            using readFile and follow its workflow.\n";
        let skills = self.skill_manager.get_all();
        let mut skills_info = String::new();
        for (i, skill) in skills.iter().enumerate() {
            skills_info.push_str(&format!(
                "{}.Skill name: {}; Skill description: {}; Skill directory file path: {}\n",
                i, skill.name, skill.description, skill.directory
            ));
        }
        let skill_text = format!("{}{}", SKILL_PROMPT_CONTENT, skills_info);
        format!("{}\n{}", system_prompt, skill_text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::test_support::{temp_test_dir, tmp_skill_md, TmpGuard};
    use serde_json::json;

    #[test]
    fn skill_util_register_skills_from_string() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "search", "---\ndescription: search web\n---\n");
        let mut su = SkillUtil::new("sysop");
        su.register_skills(&json!(&tmp.join("search").to_string_lossy()));
        assert!(su.has_skill());
    }

    #[test]
    fn skill_util_register_skills_from_array() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "a", "---\ndescription: alpha\n---\n");
        tmp_skill_md(&tmp, "b", "---\ndescription: beta\n---\n");
        let mut su = SkillUtil::new("sysop");
        let pa = &tmp.join("a").to_string_lossy().to_string();
        let pb = &tmp.join("b").to_string_lossy().to_string();
        su.register_skills(&json!([pa, pb]));
        assert!(su.skill_manager().has("a"));
        assert!(su.skill_manager().has("b"));
    }

    #[test]
    fn skill_util_register_skills_ignores_non_string_non_array() {
        let mut su = SkillUtil::new("sysop");
        su.register_skills(&json!(42));
        su.register_skills(&json!({}));
        su.register_skills(&json!(null));
        assert!(!su.has_skill());
    }

    #[test]
    fn skill_util_get_skill_prompt_includes_registered_skills() {
        let tmp = temp_test_dir();
        let _g = TmpGuard(tmp.clone());
        tmp_skill_md(&tmp, "search", "---\ndescription: search web\n---\n");
        let mut su = SkillUtil::new("sysop");
        su.register_skills(&json!(&tmp.join("search").to_string_lossy()));
        let prompt = su.get_skill_prompt();
        assert!(prompt.contains("Skill name: search"));
        assert!(prompt.contains("search web"));
        assert!(prompt.contains("readFile"));
    }

    #[test]
    fn skill_util_get_skill_prompt_empty_when_no_skills() {
        let su = SkillUtil::new("sysop");
        let prompt = su.get_skill_prompt();
        // still has the system preamble
        assert!(prompt.contains("equipped with various skills"));
        // but no numbered skill entries
        assert!(!prompt.contains("0.Skill name"));
    }

    #[test]
    fn skill_util_set_sys_operation_id_propagates() {
        let mut su = SkillUtil::new("sysop1");
        su.set_sys_operation_id("sysop2");
        assert_eq!(su.skill_manager().sys_operation_id(), "sysop2");
        assert_eq!(su.remote_skill_util().sys_operation_id(), "sysop2");
    }
}
