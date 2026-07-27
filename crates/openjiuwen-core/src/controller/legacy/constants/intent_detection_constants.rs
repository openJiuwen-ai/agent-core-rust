//! Intent detection constants. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.constants.IntentDetectionConstants`
//! (itself a mirror of Python's `IntentDetectionConstants`).
//!
//! Java exposes these as `public static final String` fields on a final
//! utility class with a private constructor. Rust uses module-level `pub
//! const` items (the idiomatic equivalent - no instantiation possible).
//!
//! `ROLE_MAP` is a small immutable mapping; [`IntentDetectionConstants::role_map`]
//! returns a freshly built `HashMap` (the map is tiny and rarely consulted,
//! so a static cache is not warranted).

use std::collections::HashMap;

/// Intent detection constant keys (Java `public static final String`).
pub struct IntentDetectionConstants;

impl IntentDetectionConstants {
    pub const USER_PROMPT: &'static str = "user_prompt";
    pub const CATEGORY_LIST: &'static str = "category_list";
    pub const DEFAULT_CLASS: &'static str = "default_class";
    pub const ENABLE_HISTORY: &'static str = "enable_history";
    pub const ENABLE_INPUT: &'static str = "enable_input";
    pub const EXAMPLE_CONTENT: &'static str = "example_content";
    pub const CHAT_HISTORY_MAX_TURN: &'static str = "chat_history_max_turn";
    pub const CHAT_HISTORY: &'static str = "chat_history";
    pub const INPUT: &'static str = "input";

    /// Default class label used when intent parsing fails (Java
    /// `IntentDetectionConstants.DEFAULT_CLASS = "分类0"`).
    pub const DEFAULT_CLASS_VALUE: &'static str = "分类0";

    /// Role display-name map (Java `ROLE_MAP`). Maps LLM message roles to
    /// localized labels used when rendering chat history for intent detection.
    pub fn role_map() -> HashMap<&'static str, &'static str> {
        let mut m = HashMap::new();
        m.insert("user", "用户");
        m.insert("assistant", "助手");
        m.insert("system", "系统");
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_map_entries() {
        let m = IntentDetectionConstants::role_map();
        assert_eq!(m.get("user"), Some(&"用户"));
        assert_eq!(m.get("assistant"), Some(&"助手"));
        assert_eq!(m.get("system"), Some(&"系统"));
    }

    #[test]
    fn const_keys_are_stable() {
        assert_eq!(IntentDetectionConstants::USER_PROMPT, "user_prompt");
        assert_eq!(IntentDetectionConstants::CATEGORY_LIST, "category_list");
        assert_eq!(IntentDetectionConstants::DEFAULT_CLASS, "default_class");
        assert_eq!(IntentDetectionConstants::DEFAULT_CLASS_VALUE, "分类0");
    }
}
