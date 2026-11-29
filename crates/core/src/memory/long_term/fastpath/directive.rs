//! 记忆指令门控——写入快链路的通用前置防线。
//!
//! 移植自 BBP demo `HostMnnModel` 的指令门控：当前批 user 消息不含显式
//! 记忆指令（「记住」「remember」等）时直接判定「无关键信息」，跳过
//! 模型抽取。下沉后直接消费结构化消息（`BaseMessage`），不再从渲染后
//! 的 prompt 文本里反解析【当前信息】段——assistant 回复里的
//!「I'll remember...」礼貌措辞天然不会泄漏成放行信号。

use crate::models::message::BaseMessage;

/// 内置指令词表（宿主 `MEMORY_DIRECTIVES` v2：记一下/请记住/别忘了 +
/// 记下来/帮我记/以后记得/记着/存一下等，中英双语）。
pub const DEFAULT_MEMORY_DIRECTIVES: [&str; 22] = [
    "remember",
    "memorize",
    "note that",
    "keep in mind",
    "don't forget",
    "do not forget",
    "write it down",
    "save this",
    "keep that",
    "记住",
    "记一下",
    "请记",
    "帮我记",
    "记录一下",
    "记下来",
    "记着",
    "以后记得",
    "别忘了",
    "别忘记",
    "别忘",
    "要记住",
    "存一下",
];

/// 拼接当前批 user 消息的文本（等价宿主 `currentInfoUserText` 的语义，
/// 但输入是结构化消息而非渲染后的 prompt）。
pub(crate) fn user_text(messages: &[BaseMessage]) -> String {
    let mut text = String::new();
    for message in messages {
        if message.role == "user" {
            text.push_str(&message.content_str());
            text.push('\n');
        }
    }
    text
}

/// 判断 user 文本是否含显式记忆指令（大小写不敏感，对齐宿主实现的
/// `lower.contains(keyword) || userText.contains(keyword)` 双重检查）。
pub(crate) fn has_memory_directive(text: &str, directives: &[&str]) -> bool {
    let lower = text.to_lowercase();
    directives
        .iter()
        .any(|directive| lower.contains(directive) || text.contains(directive))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user_message(content: &str) -> BaseMessage {
        BaseMessage {
            role: "user".to_string(),
            content: json!(content),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn user_text_collects_only_user_lines() {
        let messages = vec![
            user_message("请记住：氛围灯我喜欢红色"),
            BaseMessage {
                role: "assistant".to_string(),
                content: json!("I'll remember that!"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            user_message("还有空调24度"),
        ];
        let text = user_text(&messages);
        assert!(text.contains("氛围灯我喜欢红色"));
        assert!(text.contains("还有空调24度"));
        assert!(!text.contains("I'll remember"));
    }

    #[test]
    fn directives_are_detected_case_insensitively() {
        let text = "please REMEMBER my preference";
        assert!(has_memory_directive(text, &DEFAULT_MEMORY_DIRECTIVES));
        let text = "帮我记一下音量40";
        assert!(has_memory_directive(text, &DEFAULT_MEMORY_DIRECTIVES));
    }

    #[test]
    fn plain_chitchat_has_no_directive() {
        let text = "今天天气怎么样";
        assert!(!has_memory_directive(text, &DEFAULT_MEMORY_DIRECTIVES));
        // assistant 的礼貌性措辞不泄漏成信号（下沉后只扫 user 行）
        let text = "I'll remember that for you";
        assert!(has_memory_directive("remember", &DEFAULT_MEMORY_DIRECTIVES));
        assert!(!has_memory_directive(
            "thank you",
            &DEFAULT_MEMORY_DIRECTIVES
        ));
    }

    #[test]
    fn custom_directive_table_overrides_the_default() {
        let text = "记在脑子里";
        assert!(!has_memory_directive(text, &DEFAULT_MEMORY_DIRECTIVES));
        assert!(has_memory_directive(text, &["记在脑子里"]));
    }
}
