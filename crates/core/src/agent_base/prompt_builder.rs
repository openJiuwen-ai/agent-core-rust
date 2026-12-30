//! Section-based system prompt builder.
//!
//! Mirrors Java `com.openjiuwen.core.singleagent.prompts`
//! (`PromptSection` + `SystemPromptBuilder`, `@since 0.1.7`):
//! - `PromptSection` holds multilingual content as a `Map<String,String>`,
//!   rendered in a requested language with a default-language fallback.
//! - `SystemPromptBuilder` assembles sections, sorted by priority ascending,
//!   filtered by an assembly mode (`full`/`minimal`/`none`).
//!
//! # Divergence from Java
//! - Java `LinkedHashMap` for section content/order → Rust `HashMap<String,
//!   String>` (render fallback handles ordering irrelevance; `getAllInOrder`
//!   in SkillManager is the only place order matters, and that uses a
//!   separate `Vec`). `sections` uses `BTreeMap` so iteration + serialization
//!   is deterministic.
//! - Java `mode` is a `String` normalized to `full`/`minimal`/`none`; Rust
//!   models it as a `PromptMode` enum (full/minimal/none).
//! - `addSection` returns `this` (builder chaining); Rust `add_section`
//!   returns `&mut Self` for the same chaining idiom.
//! - Constructor parity: `new()` keeps the zero-arg signature (default
//!   `cn` + `full`) so existing call sites (`react_agent`, runner/resource
//!   tests) stay valid; `with_language` / `with_language_mode` mirror the
//!   java overloads.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

/// A named system-prompt section with multilingual content.
///
/// Java `com.openjiuwen.core.singleagent.prompts.PromptSection`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PromptSection {
    pub name: String,
    pub content: HashMap<String, String>,
    pub priority: i32,
}

/// Default language key used when no requested-language content exists.
pub const DEFAULT_LANGUAGE: &str = "cn";

impl PromptSection {
    /// Create a prompt section (java 3-arg ctor: name, content, priority).
    pub fn new(name: &str, content: HashMap<String, String>, priority: i32) -> Self {
        Self {
            name: name.to_string(),
            content,
            priority,
        }
    }

    /// Create a single-language section (common case: one language content).
    pub fn single(language: &str, name: &str, content: impl Into<String>, priority: i32) -> Self {
        Self {
            name: name.to_string(),
            content: HashMap::from([(language.to_string(), content.into())]),
            priority,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Return a defensive copy of section content (java `getContent()`).
    pub fn content(&self) -> HashMap<String, String> {
        self.content.clone()
    }

    pub fn priority(&self) -> i32 {
        self.priority
    }

    /// Render the section in the requested language.
    ///
    /// Falls back to the default language (`cn`), then to the first available
    /// value, then to `""`. Mirrors java `render(String)`.
    pub fn render(&self, language: &str) -> String {
        if !language.is_empty() {
            if let Some(v) = self.content.get(language) {
                return v.clone();
            }
        }
        if let Some(v) = self.content.get(DEFAULT_LANGUAGE) {
            return v.clone();
        }
        self.content.values().next().cloned().unwrap_or_default()
    }

    /// Count rendered characters in the requested language.
    pub fn char_count(&self, language: &str) -> usize {
        self.render(language).chars().count()
    }
}

/// Prompt assembly mode.
///
/// Java models `mode` as a `String` normalized to `"full"`/`"minimal"`/
/// `"none"`. Rust models it as an enum; `normalize_mode` is the bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PromptMode {
    /// Render every section.
    Full,
    /// Render only core sections (see `MINIMAL_SECTIONS`).
    Minimal,
    /// Render identity only.
    None,
}

impl Default for PromptMode {
    fn default() -> Self {
        PromptMode::Full
    }
}

impl PromptMode {
    /// Normalize a mode string (java `normalizeMode`): empty/unknown → `Full`,
    /// `"minimal"` → `Minimal`, `"none"` → `None`.
    pub fn normalize(mode: &str) -> Self {
        let normalized = mode.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "minimal" => PromptMode::Minimal,
            "none" => PromptMode::None,
            _ => PromptMode::Full,
        }
    }
}

/// Minimal-mode section allow-list (java `MINIMAL_SECTIONS`).
pub const MINIMAL_SECTIONS: &[&str] =
    &["identity", "safety", "skills", "tools", "runtime", "memory"];

/// System prompt builder — assembles sections into a system prompt.
///
/// Java `com.openjiuwen.core.singleagent.prompts.SystemPromptBuilder`.
#[derive(Clone)]
pub struct SystemPromptBuilder {
    language: String,
    mode: PromptMode,
    sections: BTreeMap<String, PromptSection>,
}

impl SystemPromptBuilder {
    /// Create with the default language (`cn`) and `full` mode.
    /// (Java no-arg ctor; kept zero-arg for call-site compatibility.)
    pub fn new() -> Self {
        Self {
            language: DEFAULT_LANGUAGE.to_string(),
            mode: PromptMode::Full,
            sections: BTreeMap::new(),
        }
    }

    /// Create with the requested language (java 1-arg overload).
    pub fn with_language(language: &str) -> Self {
        Self {
            language: if language.trim().is_empty() {
                DEFAULT_LANGUAGE.to_string()
            } else {
                language.to_string()
            },
            mode: PromptMode::Full,
            sections: BTreeMap::new(),
        }
    }

    /// Create with the requested language and prompt mode (java 2-arg overload).
    pub fn with_language_mode(language: &str, mode: &str) -> Self {
        Self {
            language: if language.trim().is_empty() {
                DEFAULT_LANGUAGE.to_string()
            } else {
                language.to_string()
            },
            mode: PromptMode::normalize(mode),
            sections: BTreeMap::new(),
        }
    }

    /// Add or replace a prompt section. Blank section names are ignored
    /// (java `addSection` parity). Builder-style: returns `&mut Self`.
    pub fn add_section(&mut self, section: PromptSection) -> &mut Self {
        if !section.name.trim().is_empty() {
            self.sections.insert(section.name.clone(), section);
        }
        self
    }

    /// Remove a section by name (java `removeSection`).
    pub fn remove_section(&mut self, name: &str) -> &mut Self {
        if !name.is_empty() {
            self.sections.remove(name);
        }
        self
    }

    /// Return all registered sections (java `getAllSections`).
    pub fn get_all_sections(&self) -> BTreeMap<String, PromptSection> {
        self.sections.clone()
    }

    /// Check whether the builder contains a section (java `hasSection`).
    pub fn has_section(&self, name: &str) -> bool {
        !name.is_empty() && self.sections.contains_key(name)
    }

    /// Return a section by name (java `getSection`; `None` if absent).
    pub fn get_section(&self, name: &str) -> Option<&PromptSection> {
        self.sections.get(name)
    }

    /// Return the normalized prompt assembly mode (java `getMode`).
    pub fn mode(&self) -> PromptMode {
        self.mode
    }

    /// Return the language used to render sections (java `getLanguage`).
    pub fn language(&self) -> &str {
        &self.language
    }

    /// Build the final system prompt: sections filtered by mode, sorted by
    /// priority ascending, rendered in the builder language, joined by
    /// `\n\n`, skipping empty renders. Mirrors java `build()`.
    pub fn build(&self) -> String {
        self.build_for_turn(None)
    }

    /// 只对系统模板替换本轮输入，保留其他 rail 的提示词原文和持久配置。
    pub(crate) fn build_for_turn(&self, fields: Option<&serde_json::Value>) -> String {
        let mut ordered = self.sections_for_build();
        ordered.sort_by_key(|s| s.priority);

        let mut parts = Vec::with_capacity(ordered.len());
        for section in &ordered {
            let mut rendered = section.render(&self.language);
            if section.name == "identity" && fields.is_some() && rendered.contains("{{") {
                let template = crate::models::MessagesPromptTemplate::new(&rendered);
                match template.format(fields) {
                    Ok(value) => rendered = value.text().unwrap_or(&rendered).to_owned(),
                    Err(_) => log::warn!("系统提示词变量解析失败，保留原始模板"),
                }
            }
            if !rendered.trim().is_empty() {
                parts.push(rendered);
            }
        }
        parts.join("\n\n")
    }

    /// Select the sections to build, per mode:
    /// - `Full` → all sections
    /// - `None` → only `identity`
    /// - `Minimal` → only `MINIMAL_SECTIONS`
    /// Mirrors java `getSectionsForBuild`.
    fn sections_for_build(&self) -> Vec<PromptSection> {
        match self.mode {
            PromptMode::Full => self.sections.values().cloned().collect(),
            PromptMode::None => self
                .sections
                .values()
                .filter(|s| s.name == "identity")
                .cloned()
                .collect(),
            PromptMode::Minimal => self
                .sections
                .values()
                .filter(|s| MINIMAL_SECTIONS.contains(&s.name.as_str()))
                .cloned()
                .collect(),
        }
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

    fn section(name: &str, content: &str, priority: i32) -> PromptSection {
        PromptSection::single("cn", name, content, priority)
    }

    #[test]
    fn prompt_section_render_requested_language() {
        let mut content = HashMap::new();
        content.insert("cn".to_string(), "中文".to_string());
        content.insert("en".to_string(), "english".to_string());
        let s = PromptSection::new("identity", content, 10);
        assert_eq!(s.render("en"), "english");
        assert_eq!(s.render("cn"), "中文");
    }

    #[test]
    fn prompt_section_render_falls_back_to_default_language() {
        let s = PromptSection::single("en", "identity", "hello", 10);
        // requested language absent → default "cn" absent → first value
        assert_eq!(s.render("cn"), "hello");
    }

    #[test]
    fn prompt_section_render_empty_when_no_content() {
        let s = PromptSection::new("identity", HashMap::new(), 10);
        assert_eq!(s.render("cn"), "");
        assert_eq!(s.render("en"), "");
    }

    #[test]
    fn prompt_section_char_count_uses_rendered_length() {
        let s = PromptSection::single("cn", "identity", "中文", 10);
        assert_eq!(s.char_count("cn"), 2);
        assert_eq!(s.char_count("en"), 2); // falls back to the only value
    }

    #[test]
    fn builder_empty_builds_empty() {
        assert!(SystemPromptBuilder::new().build().is_empty());
    }

    #[test]
    fn builder_add_and_render_single_section() {
        let mut b = SystemPromptBuilder::new();
        b.add_section(section("identity", "You are an assistant", 10));
        assert_eq!(b.build(), "You are an assistant");
    }

    #[test]
    fn builder_priority_sort_ascending() {
        // java sorts ascending by priority (lower first)
        let mut b = SystemPromptBuilder::new();
        b.add_section(section("low", "LOW", 1));
        b.add_section(section("high", "HIGH", 100));
        b.add_section(section("mid", "MID", 50));
        let prompt = b.build();
        let parts: Vec<&str> = prompt.split("\n\n").collect();
        assert_eq!(parts, vec!["LOW", "MID", "HIGH"]);
    }

    #[test]
    fn builder_empty_render_skipped() {
        let mut b = SystemPromptBuilder::new();
        b.add_section(section("identity", "", 10)); // empty content → skipped
        b.add_section(section("safety", "be safe", 5));
        assert_eq!(b.build(), "be safe");
    }

    #[test]
    fn builder_blank_name_ignored() {
        let mut b = SystemPromptBuilder::new();
        b.add_section(section("   ", "ignored", 10));
        assert!(!b.has_section(""));
        assert!(b.build().is_empty());
    }

    #[test]
    fn builder_replace_section_by_name() {
        let mut b = SystemPromptBuilder::new();
        b.add_section(section("identity", "v1", 10));
        b.add_section(section("identity", "v2", 10));
        assert_eq!(b.get_section("identity").unwrap().render("cn"), "v2");
        assert_eq!(b.build(), "v2");
    }

    #[test]
    fn builder_remove_section() {
        let mut b = SystemPromptBuilder::new();
        b.add_section(section("temp", "temporary", 5));
        b.remove_section("temp");
        assert!(!b.has_section("temp"));
        assert!(b.build().is_empty());
    }

    #[test]
    fn builder_has_and_get_section() {
        let mut b = SystemPromptBuilder::new();
        b.add_section(section("identity", "x", 10));
        assert!(b.has_section("identity"));
        assert!(!b.has_section("nope"));
        assert!(b.get_section("identity").is_some());
        assert!(b.get_section("nope").is_none());
        assert!(!b.has_section("")); // blank name never matches
    }

    #[test]
    fn builder_mode_full_renders_all() {
        let mut b = SystemPromptBuilder::with_language_mode("cn", "full");
        b.add_section(section("identity", "I", 1));
        b.add_section(section("safety", "S", 2));
        b.add_section(section("tools", "T", 3));
        let prompt = b.build();
        assert!(prompt.contains("I"));
        assert!(prompt.contains("S"));
        assert!(prompt.contains("T"));
    }

    #[test]
    fn builder_mode_minimal_filters_to_core_sections() {
        let mut b = SystemPromptBuilder::with_language_mode("cn", "minimal");
        b.add_section(section("identity", "I", 1));
        b.add_section(section("safety", "S", 2));
        b.add_section(section("tools", "T", 3));
        b.add_section(section("extra", "X", 4)); // not in MINIMAL_SECTIONS
        let prompt = b.build();
        assert!(prompt.contains("I"));
        assert!(prompt.contains("S"));
        assert!(prompt.contains("T"));
        assert!(!prompt.contains("X"));
    }

    #[test]
    fn builder_mode_none_renders_identity_only() {
        let mut b = SystemPromptBuilder::with_language_mode("cn", "none");
        b.add_section(section("identity", "I", 1));
        b.add_section(section("safety", "S", 2));
        b.add_section(section("tools", "T", 3));
        let prompt = b.build();
        assert_eq!(prompt, "I");
    }

    #[test]
    fn builder_mode_normalization_unknown_defaults_full() {
        let b = SystemPromptBuilder::with_language_mode("cn", "bogus");
        assert_eq!(b.mode(), PromptMode::Full);
        let b = SystemPromptBuilder::with_language_mode("cn", "  MINIMAL  ");
        assert_eq!(b.mode(), PromptMode::Minimal);
        let b = SystemPromptBuilder::with_language_mode("cn", "");
        assert_eq!(b.mode(), PromptMode::Full);
    }

    #[test]
    fn builder_language_falls_back_when_blank() {
        let b = SystemPromptBuilder::with_language("");
        assert_eq!(b.language(), "cn");
        let b = SystemPromptBuilder::with_language("   ");
        assert_eq!(b.language(), "cn");
        let b = SystemPromptBuilder::with_language("en");
        assert_eq!(b.language(), "en");
    }

    #[test]
    fn builder_renders_in_configured_language() {
        let mut content = HashMap::new();
        content.insert("cn".to_string(), "中文".to_string());
        content.insert("en".to_string(), "english".to_string());
        let mut b = SystemPromptBuilder::with_language("en");
        b.add_section(PromptSection::new("identity", content, 10));
        assert_eq!(b.build(), "english");
    }

    #[test]
    fn builder_get_all_sections_snapshot() {
        let mut b = SystemPromptBuilder::new();
        b.add_section(section("identity", "I", 1));
        b.add_section(section("safety", "S", 2));
        let all = b.get_all_sections();
        assert_eq!(all.len(), 2);
        assert!(all.contains_key("identity"));
        assert!(all.contains_key("safety"));
    }
}
