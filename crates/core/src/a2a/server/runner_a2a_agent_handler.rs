//! 与 A2A HTTP 服务共用专用 Agent 注册表、统一 Agent 工厂和任务取消逻辑。
use crate::a2a::server::openjiuwen_a2a_agent_executor::RegisteredDrive;
use crate::a2a::server::{
    a2a_task_execution_registry, A2AError, A2aAgentHandler, A2aRequestContext, StreamResponse,
    TaskState,
};
use crate::common::exception::{build_error, BaseError, StatusCode};
use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::mpsc;

/// 按智能体 ID 路由 A2A 请求。
pub struct RunnerA2aAgentHandler {
    agent_id: String,
    agent_name: String,
    agent_description: String,
}

impl RunnerA2aAgentHandler {
    /// Mirrors Java `RunnerA2aAgentHandler(String agentId)` (name defaults to
    /// the agent id, description to empty).
    pub fn new(agent_id: impl Into<String>) -> Self {
        let agent_id = agent_id.into();
        Self {
            agent_name: agent_id.clone(),
            agent_id,
            agent_description: String::new(),
        }
    }

    /// Mirrors Java `RunnerA2aAgentHandler(agentId, agentName, agentDescription)`
    /// with nulls mapped to `None` (name falls back to the agent id).
    pub fn new_with_card(
        agent_id: impl Into<String>,
        agent_name: Option<String>,
        agent_description: Option<String>,
    ) -> Self {
        let agent_id = agent_id.into();
        let agent_name = agent_name.unwrap_or_else(|| agent_id.clone());
        Self {
            agent_id,
            agent_name,
            agent_description: agent_description.unwrap_or_default(),
        }
    }
}

#[async_trait]
impl A2aAgentHandler for RunnerA2aAgentHandler {
    fn get_agent_name(&self) -> String {
        self.agent_name.clone()
    }

    fn get_agent_description(&self) -> String {
        self.agent_description.clone()
    }

    async fn invoke(&self, inputs: Value, context: &A2aRequestContext) -> Result<Value, BaseError> {
        // 同时消费输出，避免多于八个增量事件时生产者等候空位。
        let (tx, mut rx) = mpsc::channel(8);

        let drain = async {
            let mut terminal = String::new();
            while let Some(Ok(resp)) = rx.recv().await {
                if let StreamResponse::Task(task) = resp {
                    if matches!(task.status.state, TaskState::Failed | TaskState::Canceled) {
                        return Err(build_error(
                            StatusCode::SysOperationError,
                            format!("A2A task {} ended with {:?}", task.id, task.status.state),
                        ));
                    }
                    if let Some(msg) = task.status.message {
                        for part in msg.parts {
                            if let Some(text) = part.as_text() {
                                terminal.push_str(text);
                            }
                        }
                    }
                }
            }

            Ok::<_, BaseError>(terminal)
        };
        let (result, terminal) = tokio::join!(self.stream(inputs, context, tx), drain);
        result?;
        Ok(json!({ "response": terminal? }))
    }

    async fn stream(
        &self,
        inputs: Value,
        context: &A2aRequestContext,
        tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
    ) -> Result<(), BaseError> {
        RegisteredDrive::start(self.agent_id.clone(), inputs, context.clone(), tx)
            .join()
            .await
            .map_err(|error| build_error(StatusCode::SysOperationError, error.to_string()))?
    }

    fn cancel(&self, task_id: &str) {
        let _ = a2a_task_execution_registry::cancel(task_id);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runner_handler_constructor_mirrors_java_defaults() {
        let h = RunnerA2aAgentHandler::new("navi");
        assert_eq!(h.get_agent_name(), "navi");
        assert_eq!(h.get_agent_description(), "");

        let h2 = RunnerA2aAgentHandler::new_with_card(
            "navi",
            Some("NaviAgent".to_string()),
            Some("desc".to_string()),
        );
        assert_eq!(h2.get_agent_name(), "NaviAgent");
        assert_eq!(h2.get_agent_description(), "desc");

        // Java null name/description → name falls back to the agent id.
        let h3 = RunnerA2aAgentHandler::new_with_card("navi", None, None);
        assert_eq!(h3.get_agent_name(), "navi");
        assert_eq!(h3.get_agent_description(), "");
    }

    #[tokio::test]
    async fn runner_handler_stream_errors_when_agent_not_registered() {
        let handler = RunnerA2aAgentHandler::new("no-such-agent");
        let (tx, _rx) = mpsc::channel(1);
        let ctx = A2aRequestContext::builder()
            .task_id("t")
            .session_id("c")
            .build();
        let err = handler
            .stream(serde_json::json!({"query": "hi"}), &ctx, tx)
            .await
            .unwrap_err();
        assert!(
            err.message().contains("not found in any registry"),
            "got: {}",
            err.message()
        );
    }

    #[tokio::test]
    async fn runner_handler_invoke_errors_when_agent_not_registered() {
        let handler = RunnerA2aAgentHandler::new("no-such-agent");
        let ctx = A2aRequestContext::builder()
            .task_id("t")
            .session_id("c")
            .build();
        let err = handler
            .invoke(serde_json::json!({"query": "hi"}), &ctx)
            .await
            .unwrap_err();
        assert!(
            err.message().contains("not found in any registry"),
            "got: {}",
            err.message()
        );
    }
}
