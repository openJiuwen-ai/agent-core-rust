//! 单次输入进入本地会话的边界。每个观察者只关联一次输入，可与其他输入并发。
use crate::{
    common::exception::{build_error, BaseError, StatusCode},
    duplexagent::{
        session::{Attributes, Matcher, PortResult, Session},
        DuplexReActAgent, SessionObserver,
    },
    models::message::BaseMessage,
    session::{create_agent_session, SessionApi},
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc};

#[path = "../host/output_queue.rs"]
mod output_queue;
pub use super::agent::BoundInput as LocalInvocation;
pub use output_queue::OutputQueue;

/// 宿主可在提交前核验输入，并对已完成的工具批次进行匹配。
/// 回调可能从不同的工作线程触发，不能阻塞或等待同一会话的下一次事件。
pub trait InputObserver: SessionObserver {
    /// 可选的语音拒识端口。只由正式用户轮的 RACE 调用，静默、无工具的命中才生效。
    fn rejection_matcher(&self) -> Option<&dyn Matcher> {
        None
    }

    /// 输入入队前调用一次。返回 false 放弃该输入，不会触发模型或匹配器。
    ///
    /// # Errors
    /// 宿主无法完成核验时返回端口错误，该输入不会入队。
    fn before_submit(&self) -> PortResult<bool> {
        Ok(true)
    }

    /// 返回 None 让模型续轮，空串表示静默命中。输入只包含本批的真实工具回执。
    ///
    /// # Errors
    /// 无法读取结果时返回端口错误。
    fn match_tools(&self, _batch: &[BaseMessage]) -> PortResult<Option<String>> {
        Ok(None)
    }
}

/// 宿主请求参数，宿主应在构造执行上下文时确定唯一标识。
#[derive(Debug, Clone)]
pub struct DuplexTurnStartRequest {
    /// 同一段对话复用的会话 ID。
    pub session_id: String,
    /// 文本请求含 query，语音请求关联音频片段。合并窗口在首次装配时固定。
    pub message: Value,
    /// 宿主可以在提交前补充轮次 ID。
    pub turn_id: Option<String>,
}

impl DuplexTurnStartRequest {
    /// 用会话标识和消息构造请求，文本消息需含非空 query。
    pub fn new(session_id: impl Into<String>, message: Value) -> Self {
        Self {
            session_id: session_id.into(),
            message,
            turn_id: None,
        }
    }
}

/// 执行器收到的输入，会话标识跨轮次不变。
#[derive(Clone)]
pub struct DuplexTurnContext {
    /// 当前轮次的唯一标识。
    pub turn_id: String,
    /// 同一段对话复用的会话 ID。
    pub session_id: String,
    /// 文本请求含 query，语音请求关联音频片段。合并窗口在首次装配时固定。
    pub message: Value,
    observer: Option<Arc<dyn InputObserver>>,
}

impl std::fmt::Debug for DuplexTurnContext {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DuplexTurnContext")
            .field("turn_id", &self.turn_id)
            .field("session_id", &self.session_id)
            .field("has_observer", &self.observer.is_some())
            .finish_non_exhaustive()
    }
}

impl DuplexTurnContext {
    /// 创建单轮执行上下文。使用独立的轮次 ID，并在多轮调用中复用会话 ID。
    pub fn new(turn_id: impl Into<String>, session_id: impl Into<String>, message: Value) -> Self {
        Self {
            turn_id: turn_id.into(),
            session_id: session_id.into(),
            message,
            observer: None,
        }
    }

    /// 绑定本次输入的接收端，回答正文经 on_sealed 交付，返回值只表示收尾状态。
    pub fn with_observer(mut self, observer: Arc<dyn InputObserver>) -> Self {
        self.observer = Some(observer);
        self
    }
}

/// 轮次执行器。未来被取消时应停止尚未执行的工作。
#[async_trait]
pub trait DuplexTurnExecutor: Send + Sync {
    /// 在首次打开会话前绑定窗口。自有执行器默认自行管理配置。
    ///
    /// # Errors
    /// 配置无效或引擎已关闭时返回错误。
    fn configure_window(&self, _wait_ms: u64, _extend_ms: u64) -> Result<(), BaseError> {
        Ok(())
    }
    /// 执行单轮并返回最终输出。
    /// # Errors
    /// 模型、工具或会话执行失败时返回错误。
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError>;
}

/// 将文本和音频送入同一个双工会话引擎，由正式轮仲裁模型和匹配器。
pub struct SingleAgentTurnExecutor {
    agent: Arc<DuplexReActAgent>,
}
impl SingleAgentTurnExecutor {
    /// 为指定智能体创建输入执行器。
    pub fn new(agent: Arc<DuplexReActAgent>) -> Self {
        Self { agent }
    }
    /// 将文本和输出观察者绑定到已打开的本地会话，不提交消息。
    ///
    /// # Errors
    /// 作用域不一致、会话已关闭或文本为空时返回错误。
    pub fn bind(
        &self,
        session: &Session,
        context: &DuplexTurnContext,
    ) -> Result<LocalInvocation, BaseError> {
        self.bind_inputs(session, context, json!({"query":context.message["query"]}))
    }

    pub(crate) fn bind_inputs(
        &self,
        session: &Session,
        context: &DuplexTurnContext,
        inputs: Value,
    ) -> Result<LocalInvocation, BaseError> {
        let sid = &context.session_id;
        let host = create_agent_session(Some(sid), Some(self.agent.card().id()));
        host.update_state(&HashMap::from([(
            "team.turnId".to_owned(),
            Value::String(context.turn_id.clone()),
        )]))?;
        self.agent
            .bind(session, inputs, &host, context.observer.clone())
    }

    pub(crate) async fn open(&self, sid: &str) -> Result<Session, BaseError> {
        self.agent
            .open_session(self.agent.scope(sid), Attributes::new())
            .await
            .map_err(|e| turn_error("SESSION_OPEN", e.to_string()))
    }

    pub(crate) async fn execute(
        &self,
        session: &Session,
        context: &DuplexTurnContext,
        binding: LocalInvocation,
    ) -> Result<Value, BaseError> {
        if let Some(host) = &context.observer {
            let active = host
                .before_submit()
                .map_err(|e| turn_error("INPUT_OBSERVER", e.to_string()))?;
            if !active {
                return Err(turn_error("TURN_INACTIVE", "input cancelled or superseded"));
            }
        }
        let request = session.submit(binding.input());
        binding.finish(request).await
    }
}

#[async_trait]
impl DuplexTurnExecutor for SingleAgentTurnExecutor {
    fn configure_window(&self, wait_ms: u64, extend_ms: u64) -> Result<(), BaseError> {
        self.agent.configure_window(wait_ms, extend_ms).map(|_| ())
    }

    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        let session = self.open(&context.session_id).await?;
        let binding = self.bind(&session, &context)?;
        self.execute(&session, &context, binding).await
    }
}

fn turn_error(code: &str, message: impl Into<String>) -> BaseError {
    build_error(StatusCode::Error, format!("{code}: {}", message.into()))
}
