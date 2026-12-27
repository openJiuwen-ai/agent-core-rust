//! A2A 请求的智能体执行边界。
use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::a2a::server::runner_a2a_agent_handler::RunnerA2aAgentHandler;
use crate::a2a::server::{A2AError, A2aRequestContext, StreamResponse};
use crate::common::exception::BaseError;

/// 提供调用、流式输出和取消能力。
#[async_trait]
pub trait A2aAgentHandler: Send + Sync {
    /// Agent name used to build the published AgentCard.
    fn get_agent_name(&self) -> String;

    /// Agent description used to build the published AgentCard.
    fn get_agent_description(&self) -> String;

    /// Blocking invocation (Java) — rust drives the stream to completion and
    /// returns the terminal payload.
    async fn invoke(&self, inputs: Value, context: &A2aRequestContext) -> Result<Value, BaseError>;

    /// Streaming invocation.
    async fn stream(
        &self,
        inputs: Value,
        context: &A2aRequestContext,
        tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
    ) -> Result<(), BaseError>;

    /// Cancel an in-flight task.
    fn cancel(&self, task_id: &str);
    /// 使用注册表中指定的智能体处理请求。
    fn runner(agent_id: impl Into<String>) -> RunnerA2aAgentHandler {
        RunnerA2aAgentHandler::new(agent_id)
    }
}
