use crate::agent_base::react_config::ReActConfig;

/// 端侧本地回合的模型、提示词和增量输出选项。
pub struct ReactRuntimeConfig {
    pub(super) react: ReActConfig,
    pub(super) prompt: String,
    pub(super) streaming: bool,
}

impl ReactRuntimeConfig {
    /// 采用给定模型和系统提示词，默认使用非流式请求。
    pub fn new(react: ReActConfig, system_prompt: impl Into<String>) -> Self {
        Self {
            react,
            prompt: system_prompt.into(),
            streaming: false,
        }
    }

    /// 启用或关闭流式模型请求。仅流式消费方接收文本增量。
    pub fn with_streaming(mut self, enabled: bool) -> Self {
        self.streaming = enabled;
        self
    }
}
