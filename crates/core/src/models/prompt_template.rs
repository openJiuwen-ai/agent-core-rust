use serde::{Deserialize, Serialize};

/// Prompt template with placeholder support.
///
/// Renders `{variable}` placeholders in a template string using provided values.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptTemplate {
    pub content: String,
}

impl PromptTemplate {
    pub fn new(content: &str) -> Self {
        Self {
            content: content.to_string(),
        }
    }

    /// Format the template by replacing `{key}` placeholders with values from the map.
    ///
    /// Missing keys are left as-is (no error thrown on the formatting path).
    pub fn format(&self, values: &serde_json::Value) -> Self {
        let mut result = self.content.clone();

        if let serde_json::Value::Object(map) = values {
            for (key, value) in map {
                let placeholder = format!("{{{}}}", key);
                let replacement = match value {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                result = result.replace(&placeholder, &replacement);
            }
        }

        Self { content: result }
    }

    pub fn content(&self) -> &str {
        &self.content
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_template_new() {
        let template = PromptTemplate::new("Hello {name}!");
        assert_eq!(template.content(), "Hello {name}!");
    }

    #[test]
    fn prompt_template_format() {
        let template = PromptTemplate::new("Hello {name}, you are {role}!");
        let formatted = template.format(&serde_json::json!({"name": "Alice", "role": "admin"}));
        assert_eq!(formatted.content(), "Hello Alice, you are admin!");
    }

    #[test]
    fn prompt_template_format_missing_key() {
        let template = PromptTemplate::new("Hello {name} from {city}!");
        let formatted = template.format(&serde_json::json!({"name": "Bob"}));
        assert_eq!(formatted.content(), "Hello Bob from {city}!");
    }

    #[test]
    fn prompt_template_format_non_string_value() {
        let template = PromptTemplate::new("Count: {count}");
        let formatted = template.format(&serde_json::json!({"count": 42}));
        assert_eq!(formatted.content(), "Count: 42");
    }
}
