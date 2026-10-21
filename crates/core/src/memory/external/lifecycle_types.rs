//! `MemoryProvider` 生命周期钩子用的值类型（方案 §3 C3 的配套类型）。
//!
//! 这些类型是**宿主 ↔ 引擎**在生命周期钩子上的数据形状。它们与
//! `ProviderCallContext` 的区别是：上下文说"这是谁的哪一轮"，这里说
//! "这一轮发生了什么"。
//!
//! # 为什么不用现有的 `serde_json::Value`
//!
//! `prefetch(query) -> String` / `sync_turn(user, assistant)` 这两个老方法只传了
//! 字符串，因为上游 Python 的 ABC 就是这么写的。生命周期要传的是"一条用户消息"
//! 与"一轮模型输出"，用强类型才能让适配器在边界上做正确的默认转换，
//! 而不是靠字段名猜。
//!
//! # 为什么 images 用 base64 而不是路径
//!
//! 与 TaiChu 的 `InlineImage` 一致：信封自包含，引擎拿不到宿主的文件系统布局。
//! 第一版多模态能力默认关，这个字段通常为空。

use serde_json::Value;

/// 一条内联图片。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InlineImage {
    /// MIME 类型，如 `image/jpeg`。
    pub mime_type: String,
    /// base64 编码的图片字节。
    pub data_base64: String,
}

/// 用户消息的来源。三者语义不同，抽取策略可能不同。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InteractionSource {
    /// 用户主动发起的提问。
    #[default]
    Prompt,
    /// 用户中途插话（打断）。
    Steer,
    /// 追问。
    FollowUp,
}

impl InteractionSource {
    /// 从宿主信封的字符串标签解析；未知标签按 `Prompt` 处理
    /// （宿主侧协议错误不该让记忆失败）。
    pub fn from_label(label: &str) -> Self {
        match label.trim().to_ascii_lowercase().as_str() {
            "steer" => Self::Steer,
            "follow_up" | "followup" => Self::FollowUp,
            _ => Self::Prompt,
        }
    }

    /// 反向：给日志与适配器用的稳定标签。
    pub fn as_label(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Steer => "steer",
            Self::FollowUp => "follow_up",
        }
    }
}

/// 一条用户消息，按记忆需要的形状。
#[derive(Clone, Debug, Default)]
pub struct InteractionInput {
    /// 用户这句话的原始文本。
    pub user_text: String,
    /// 来源。
    pub source: InteractionSource,
    /// 本轮携带的图片。第一版通常为空（多模态默认关）。
    pub images: Vec<InlineImage>,
    /// 本轮序号（从 0 开始）。
    pub turn_index: u32,
}

/// 一轮模型输出，按记忆需要的形状。
#[derive(Clone, Debug, Default)]
pub struct TurnInput {
    /// 助手这一轮的回复文本；工具调用轮次可能没有。
    pub assistant_text: Option<String>,
    /// 本轮的工具调用结果（序列化后），抽取时可据此判断"做了什么"。
    pub tool_results: Vec<Value>,
    /// 停止原因（`stop` / `tool_calls` / `length` …）。
    pub stop_reason: Option<String>,
}

/// 注入给宿主的一段文本。
///
/// 空 `text` 表示**不注入** —— 调用方应跳过提示词改写，而不是塞一个空块。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Injection {
    /// 要注入的文本。
    pub text: String,
    /// 本次注入涉及的记忆 id，用于调试与效果归因。
    pub memory_ids: Vec<String>,
}

impl Injection {
    /// 没有任何要注入的内容。
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// 从一段文本构造（无归因 id）。
    pub fn text_only(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            memory_ids: Vec::new(),
        }
    }
}

/// 进程级销毁报告。
///
/// **`dropped_records` 必须如实上报，不能吞** —— 端侧为省体积开启 `panic="abort"`，
/// 异常退出时 `Drop` 不执行，有界刷盘是唯一的落盘保证；丢了多少条必须让宿主看见。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DestroyReport {
    /// 成功刷盘的条数。
    pub flushed_records: usize,
    /// 超出时间预算被丢弃的条数。
    pub dropped_records: usize,
    /// 本次销毁耗时（毫秒）。
    pub elapsed_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_injection_is_empty() {
        assert!(Injection::default().is_empty());
        assert!(!Injection::text_only("x").is_empty());
    }

    #[test]
    fn interaction_source_round_trips() {
        for source in [
            InteractionSource::Prompt,
            InteractionSource::Steer,
            InteractionSource::FollowUp,
        ] {
            assert_eq!(InteractionSource::from_label(source.as_label()), source);
        }
    }

    #[test]
    fn unknown_source_label_degrades_to_prompt() {
        assert_eq!(
            InteractionSource::from_label("something-else"),
            InteractionSource::Prompt
        );
        assert_eq!(InteractionSource::from_label(""), InteractionSource::Prompt);
    }

    #[test]
    fn turn_input_defaults_are_empty() {
        let turn = TurnInput::default();
        assert!(turn.assistant_text.is_none());
        assert!(turn.tool_results.is_empty());
        assert!(turn.stop_reason.is_none());
    }
}
