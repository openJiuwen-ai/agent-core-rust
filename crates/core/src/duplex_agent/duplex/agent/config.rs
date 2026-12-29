use crate::agent_base::react_config::ReActConfig;

/// 端侧本地回合的模型、提示词和增量输出选项。
pub struct ReactRuntimeConfig {
    pub(super) react: ReActConfig,
    pub(super) prompt: String,
    pub(super) streaming: bool,
    pub(super) session_checkpoint: bool,
}

impl ReactRuntimeConfig {
    /// 采用给定模型和系统提示词，默认使用非流式请求。
    pub fn new(react: ReActConfig, system_prompt: impl Into<String>) -> Self {
        Self {
            react,
            prompt: system_prompt.into(),
            streaming: false,
            session_checkpoint: false,
        }
    }

    /// 启用或关闭流式模型请求。仅流式消费方接收文本增量。
    pub fn with_streaming(mut self, enabled: bool) -> Self {
        self.streaming = enabled;
        self
    }

    /// 启用跨实例的双工历史恢复，默认关闭。首次使用会话时绑定宿主 Session 的检查点。
    ///
    /// 关闭旧智能体后，相同作用域的新实例可恢复已提交的对话，无法续跑在途工具。
    /// 同一作用域同时只允许一个写入实例。显式释放会话会删除该作用域的检查点。
    pub fn with_session_checkpoint(mut self, enabled: bool) -> Self {
        self.session_checkpoint = enabled;
        self
    }
}
