//! 会话装配入口。每次启动单独创建容量池和会话注册表。
use super::{super::session_api::*, agent_runtime::Agent};

/// 双工会话引擎的组装入口。宿主通过 Bindings 注入模型、上下文、工具和输出。
pub struct SessionEngine;

impl SessionEngine {
    /// 校验并启动一个智能体。后续异步操作应在同一 Tokio 运行时中执行。
    ///
    /// # Errors
    /// 定义、匹配器注册或 DA 回复通道不符合契约时返回校验错误。
    pub fn start(definition: Definition, bindings: Bindings) -> PortResult<Agent> {
        Self::start_with_options(definition, bindings, ReceiptBoundary::Commit, None)
    }

    pub(crate) fn start_with_options(
        definition: Definition,
        bindings: Bindings,
        boundary: ReceiptBoundary,
        diagnostics: Option<SessionDiagnostics>,
    ) -> PortResult<Agent> {
        Agent::start(definition, bindings, boundary, diagnostics)
    }

    /// 启动带有会话诊断的智能体，供宿主在可控环境中记录调度和投递顺序。
    ///
    /// 回调依次收到会话代际、邮箱状态或 `TRACE` 标记、结构化事件。状态通知的数据为
    /// JSON null。不同会话可能并发调用，回调不得阻塞或重入会话。事件可能含原始对话，
    /// 仅在明确需要采集诊断信息时使用；普通运行应使用 [Self::start]。
    ///
    /// # Errors
    /// 定义、匹配器注册或 DA 回复通道不符合契约时返回校验错误。
    pub fn start_with_diagnostics(
        definition: Definition,
        bindings: Bindings,
        observer: impl Fn(u64, &str, serde_json::Value) + Send + Sync + 'static,
    ) -> PortResult<Agent> {
        Self::start_with_options(
            definition,
            bindings,
            ReceiptBoundary::Commit,
            Some(std::sync::Arc::new(observer)),
        )
    }
}
