//! Config of the Intent Detection component. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.config.IntentDetectionConfig`
//! (lombok `@Data @Builder` with `@Builder.Default` initializers).

use serde_json::Value;

/// Intent detection configuration. All fields default to the Java
/// `@Builder.Default` values; use struct-update syntax to override.
///
/// Note: [`Default`] is implemented manually (not derived) so non-empty
/// Java defaults like `default_class = "分类0"` and `chat_history_max_turn = 100`
/// are preserved by `..Default::default()`.
#[derive(Debug, Clone, PartialEq)]
pub struct IntentDetectionConfig {
    /// Free-form category info blob (Java default `""`).
    pub category_info: String,
    /// Ordered category labels (Java default empty list).
    pub category_list: Vec<String>,
    /// Intent detection prompt templates (Java default empty list of maps).
    pub intent_detection_template: Vec<Value>,
    /// User prompt prefix (Java default `""`).
    pub user_prompt: String,
    /// Max chat-history turns retained for detection (Java default `100`).
    pub chat_history_max_turn: i32,
    /// Fallback category when detection is inconclusive (Java default `"分类0"`).
    pub default_class: String,
    /// Whether chat history is fed to the detector (Java default `false`).
    pub enable_history: bool,
    /// Whether the current user input is fed to the detector (Java default `true`).
    pub enable_input: bool,
    /// Few-shot example content lines (Java default empty list).
    pub example_content: Vec<String>,
}

impl IntentDetectionConfig {
    /// Construct with Java `@Builder.Default` values.
    pub fn new() -> Self {
        Self {
            category_info: String::new(),
            category_list: Vec::new(),
            intent_detection_template: Vec::new(),
            user_prompt: String::new(),
            chat_history_max_turn: 100,
            default_class: "分类0".to_string(),
            enable_history: false,
            enable_input: true,
            example_content: Vec::new(),
        }
    }
}

impl Default for IntentDetectionConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_java() {
        let c = IntentDetectionConfig::new();
        assert_eq!(c.category_info, "");
        assert!(c.category_list.is_empty());
        assert!(c.intent_detection_template.is_empty());
        assert_eq!(c.user_prompt, "");
        assert_eq!(c.chat_history_max_turn, 100);
        assert_eq!(c.default_class, "分类0");
        assert!(!c.enable_history);
        assert!(c.enable_input);
        assert!(c.example_content.is_empty());
    }

    #[test]
    fn struct_update_overrides() {
        let c = IntentDetectionConfig {
            user_prompt: "p".into(),
            chat_history_max_turn: 5,
            ..Default::default()
        };
        assert_eq!(c.user_prompt, "p");
        assert_eq!(c.chat_history_max_turn, 5);
        // Untouched fields keep Java defaults via new()-based Default.
        assert_eq!(c.default_class, "分类0");
    }
}
