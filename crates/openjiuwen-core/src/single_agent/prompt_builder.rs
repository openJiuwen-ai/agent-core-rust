use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A named section in the system prompt with priority ordering.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptSection {
    pub name: String,
    pub content: serde_json::Value,
    pub priority: i32,
}

/// System prompt builder — builds the system prompt from prioritized sections.
///
/// Sections are sorted by priority (higher = earlier in the prompt).
/// Sections with the same name can be updated; empty content removes them.
pub struct SystemPromptBuilder {
    sections: BTreeMap<String, PromptSection>,
}

impl SystemPromptBuilder {
    pub fn new() -> Self {
        Self { sections: BTreeMap::new() }
    }

    /// Add or update a section. If content is empty, remove the section.
    pub fn add_section(&mut self, section: PromptSection) {
        let content_str = match &section.content {
            serde_json::Value::String(s) => s.trim().to_string(),
            serde_json::Value::Object(map) => {
                // Handle multilingual content {"cn": "...", "en": "..."}
                map.get("cn").or_else(|| map.get("en"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default()
            }
            other => serde_json::to_string(other).unwrap_or_default().trim().to_string(),
        };

        if content_str.is_empty() {
            self.sections.remove(&section.name);
        } else {
            self.sections.insert(section.name.clone(), section);
        }
    }

    /// Remove a section by name.
    pub fn remove_section(&mut self, name: &str) {
        self.sections.remove(name);
    }

    /// Build the final system prompt by concatenating all sections sorted by priority.
    pub fn build(&self) -> String {
        let mut sorted: Vec<&PromptSection> = self.sections.values().collect();
        sorted.sort_by_key(|s| -s.priority); // Higher priority first

        sorted.iter()
            .map(|s| {
                match &s.content {
                    serde_json::Value::String(text) => text.clone(),
                    serde_json::Value::Object(map) => {
                        map.get("cn").or_else(|| map.get("en"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string()
                    }
                    other => other.to_string(),
                }
            })
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

impl Default for SystemPromptBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_builder_empty() {
        let builder = SystemPromptBuilder::new();
        assert!(builder.build().is_empty());
    }

    #[test]
    fn prompt_builder_add_section() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section(PromptSection {
            name: "identity".into(),
            content: serde_json::Value::String("You are an assistant".into()),
            priority: 10,
        });
        assert_eq!(builder.build(), "You are an assistant");
    }

    #[test]
    fn prompt_builder_priority_ordering() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section(PromptSection {
            name: "low".into(),
            content: serde_json::Value::String("LOW".into()),
            priority: 1,
        });
        builder.add_section(PromptSection {
            name: "high".into(),
            content: serde_json::Value::String("HIGH".into()),
            priority: 100,
        });
        builder.add_section(PromptSection {
            name: "mid".into(),
            content: serde_json::Value::String("MID".into()),
            priority: 50,
        });
        let prompt = builder.build();
        // Higher priority first
        assert!(prompt.starts_with("HIGH"));
        let parts: Vec<&str> = prompt.split("\n\n").collect();
        assert_eq!(parts[0], "HIGH");
        assert_eq!(parts[1], "MID");
        assert_eq!(parts[2], "LOW");
    }

    #[test]
    fn prompt_builder_remove_section() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section(PromptSection {
            name: "temp".into(),
            content: serde_json::Value::String("temporary".into()),
            priority: 5,
        });
        builder.remove_section("temp");
        assert!(builder.build().is_empty());
    }

    #[test]
    fn prompt_builder_empty_content_removes() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section(PromptSection {
            name: "identity".into(),
            content: serde_json::Value::String("You are an assistant".into()),
            priority: 10,
        });
        builder.add_section(PromptSection {
            name: "identity".into(),
            content: serde_json::Value::String("".into()),
            priority: 10,
        });
        assert!(builder.build().is_empty());
    }

    #[test]
    fn prompt_builder_multilingual_content() {
        let mut builder = SystemPromptBuilder::new();
        builder.add_section(PromptSection {
            name: "identity".into(),
            content: serde_json::json!({"cn": "你是一个助手", "en": "You are an assistant"}),
            priority: 10,
        });
        let prompt = builder.build();
        assert_eq!(prompt, "你是一个助手");
    }
}
