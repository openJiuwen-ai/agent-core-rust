//! 迁移自 Java `singleagent/prompts/SystemPromptBuilderTest.java`。

use std::collections::HashMap;

use openjiuwen_core::single_agent::prompt_builder::{PromptMode, PromptSection, SystemPromptBuilder};

fn section(name: &str, content: &str, priority: i32) -> PromptSection {
    PromptSection::new(
        name,
        HashMap::from([("cn".to_string(), content.to_string())]),
        priority,
    )
}

#[test]
fn build_sorts_sections_by_priority_ascending() {
    // Java `buildSortsSectionsByPriorityAscending`。
    let mut builder = SystemPromptBuilder::new();
    builder.add_section(section("high", "third", 30));
    builder.add_section(section("low", "first", 10));
    builder.add_section(section("mid", "second", 20));
    assert_eq!(builder.build(), "first\n\nsecond\n\nthird");
}

#[test]
fn add_section_same_name_overwrites() {
    // Java `addSectionWithSameNameOverwritesPreviousEntry`。
    let mut builder = SystemPromptBuilder::new();
    builder.add_section(section("rules", "old", 10));
    builder.add_section(section("rules", "new", 20));
    assert_eq!(builder.get_all_sections().len(), 1);
    assert_eq!(builder.get_section("rules").unwrap().render("cn"), "new");
    assert_eq!(builder.get_section("rules").unwrap().priority, 20);
}

#[test]
fn render_falls_back_to_default_language() {
    // Java `renderFallsBackToDefaultLanguage`。
    let mut content = HashMap::new();
    content.insert("cn".to_string(), "中文".to_string());
    let section = PromptSection::new("rules", content, 10);
    assert_eq!(section.render("en"), "中文");
    assert_eq!(section.char_count("en"), 2);
}

#[test]
fn remove_section_deletes_it() {
    // Java `removeSectionDeletesItFromBuilder`。
    let mut builder = SystemPromptBuilder::new();
    builder.add_section(section("rules", "text", 10));
    builder.remove_section("rules");
    assert!(!builder.has_section("rules"));
    assert!(builder.build().is_empty());
}

#[test]
fn prompt_mode_none_keeps_identity_only() {
    // Java `promptModeNoneKeepsIdentityOnly`。
    let mut builder = SystemPromptBuilder::with_language_mode("cn", "none");
    builder.add_section(section("identity", "identity", 10));
    builder.add_section(section("tools", "tools", 20));
    assert_eq!(builder.language(), "cn");
    assert_eq!(builder.mode(), PromptMode::None);
    assert_eq!(builder.build(), "identity");
}

#[test]
fn prompt_mode_minimal_keeps_core_sections_only() {
    // Java `promptModeMinimalKeepsCoreSectionsOnly`。
    let mut builder = SystemPromptBuilder::with_language_mode("cn", "minimal");
    builder.add_section(section("identity", "identity", 10));
    builder.add_section(section("tools", "tools", 20));
    // project_memory 不在 MINIMAL_SECTIONS 列表 → 被过滤。
    builder.add_section(section("project_memory", "memory file", 30));
    assert_eq!(builder.mode(), PromptMode::Minimal);
    assert_eq!(builder.build(), "identity\n\ntools");
}

#[test]
fn invalid_prompt_mode_falls_back_to_full() {
    // Java `invalidPromptModeFallsBackToFull`。
    let mut builder = SystemPromptBuilder::with_language_mode("cn", "compact");
    builder.add_section(section("identity", "identity", 10));
    builder.add_section(section("project_memory", "memory file", 20));
    assert_eq!(builder.mode(), PromptMode::Full);
    assert_eq!(builder.build(), "identity\n\nmemory file");
}