//! prompt 模块测试迁移。
//!
//! 迁移自 Java `prompt/PromptAssembleTest.java`。
//!
//! ## 迁移说明 / 差异
//! Java 测试覆盖 `PromptTemplate`、`PromptAssembler`、`TextableVariable`、
//! `DictableVariable`、`Variable` 多个类。Rust 侧 `openjiuwen_core::models::PromptTemplate`
//! （实现于 crate 私有的 `foundation::prompt::template`）
//! 仅实现了最小化的 `PromptTemplate`（`content` 字符串 + `new` + `format`），
//! 且占位符语法为单花括号 `{key}`（Java 为双花括号 `{{key}}`，并支持自定义定界符）。
//! 因此：
//! - 迁移：`PromptTemplate` 的 `format`（全量替换 / 缺失键保留 / 非字符串值 /
//!   冗余键忽略 / 空 map 深拷贝）。
//! - 跳过：`PromptAssembler`、`TextableVariable`、`DictableVariable`、`Variable`
//!   及其 `getInputKeys`/`eval`/`update`/`toMessages` 等 —— Rust 未迁移这些类。

use openjiuwen_core::models::PromptTemplate;

#[cfg(test)]
mod prompt_template_tests {
    use super::*;

    #[test]
    fn format_string_template_with_all_variables() {
        let template = PromptTemplate::new("`#system#`你是一个精通{domain}领域的问答助手`#user#`{memory}");
        let formatted = template.format(&serde_json::json!({
            "domain": "数学",
            "memory": "用户消息内容"
        }));
        assert_eq!(formatted.content(), "`#system#`你是一个精通数学领域的问答助手`#user#`用户消息内容");
    }

    #[test]
    fn format_preserves_unfilled_placeholders() {
        let template = PromptTemplate::new("Hello {name} from {city}!");
        let formatted = template.format(&serde_json::json!({"name": "Bob"}));
        let content = formatted.content();
        assert!(content.contains("{city}"), "占位符应保留，实际: {}", content);
        assert!(content.contains("Bob"), "缺失键应替换，实际: {}", content);
    }

    #[test]
    fn format_non_string_value_converted_to_string() {
        let template = PromptTemplate::new("This value is {value}.");
        let formatted = template.format(&serde_json::json!({"value": 42}));
        assert_eq!(formatted.content(), "This value is 42.");
    }

    #[test]
    fn format_redundant_keywords_ignored() {
        let template = PromptTemplate::new("Hi {name}");
        let formatted = template.format(&serde_json::json!({"name": "Bob", "age": 20}));
        assert_eq!(formatted.content(), "Hi Bob");
    }

    #[test]
    fn format_empty_keywords_returns_copy_of_content() {
        let template = PromptTemplate::new("Hello {name}");
        let copy = template.format(&serde_json::json!({}));
        assert_eq!(copy.content(), template.content());
    }

    #[test]
    fn format_null_keywords_returns_copy_of_content() {
        let template = PromptTemplate::new("Hello {name}");
        let copy = template.format(&serde_json::Value::Null);
        assert_eq!(copy.content(), template.content());
    }
}