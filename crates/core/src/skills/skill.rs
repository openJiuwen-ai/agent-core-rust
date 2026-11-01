//! `Skill`：一条技能的 name / description / directory / mtime。

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Skill
// ---------------------------------------------------------------------------

/// A registered skill with its metadata.
///
/// Java `com.openjiuwen.core.singleagent.skills.Skill` (`@Data @Builder`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Skill {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub directory: String,
    /// Mirrors java `updateAt` (`@Builder.Default = 0L`); unix epoch millis.
    #[serde(default)]
    pub update_at: i64,
}

impl Skill {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        directory: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            directory: directory.into(),
            update_at: 0,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn directory(&self) -> &str {
        &self.directory
    }
    pub fn update_at(&self) -> i64 {
        self.update_at
    }
    pub fn set_update_at(&mut self, mtime: i64) {
        self.update_at = mtime;
    }
}

impl std::fmt::Display for Skill {
    /// Mirrors java `toString()`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Skill: {}\nDescription: {}\nDirectory: {}",
            self.name, self.description, self.directory
        )
    }
}

impl Skill {
    /// Compact representation matching java `toRepr()` (description truncated
    /// to 30 chars).
    pub fn to_repr(&self) -> String {
        let desc = if self.description.len() > 30 {
            format!("{}...", &self.description[..30])
        } else {
            self.description.clone()
        };
        format!(
            "[Skill: {} / Description: {} / Directory: {}]",
            self.name, desc, self.directory
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_display_and_repr() {
        let s = Skill::new("search", "searches the web", "/skills/search");
        assert_eq!(
            s.to_string(),
            "Skill: search\nDescription: searches the web\nDirectory: /skills/search"
        );
        let repr = s.to_repr();
        assert!(repr.starts_with(
            "[Skill: search / Description: searches the web / Directory: /skills/search]"
        ));
    }

    #[test]
    fn skill_repr_truncates_long_description() {
        let long = "x".repeat(40);
        let s = Skill::new("n", long.clone(), "/d");
        let repr = s.to_repr();
        assert!(repr.contains("xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx..."));
        assert!(!repr.contains(&long)); // full long not present
    }

    #[test]
    fn skill_serde_roundtrip() {
        let s = Skill::new("a", "b", "c");
        let st = serde_json::to_string(&s).unwrap();
        let back: Skill = serde_json::from_str(&st).unwrap();
        assert_eq!(s, back);
    }
}
