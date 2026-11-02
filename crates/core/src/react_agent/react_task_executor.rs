use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;
use std::sync::Arc;

use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::react_config::ReActConfig;
use crate::controller::modules::task_executor::{
    CancelCheckResult, PauseCheckResult, TaskExecutor,
};
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::data_frame::DataFrame;
use crate::controller::task::TaskFilter;
use crate::react_agent::ReActAgent;
use crate::session::session::{create_agent_session, Session};

/// Built-in default task executor that runs a ReAct loop.
///
/// 需要同时启用 `react_agent` 和 `controller` feature；独立调用
/// [`ReActAgent`] 不需要此适配器或 Controller 运行时。
///
/// Wraps a freshly-built [`ReActAgent`] (the same proven sink behind 3d-4's
/// `JniReActAgent` / `Runner.runAgent`) and exposes it as a controller
/// [`TaskExecutor`]. Each `execute_ability` call:
///   1. reads the task's `inputs` (a `DataFrame::text(query)`) back from the
///      task manager to recover the user query,
///   2. builds a fresh ReActAgent + a throwaway session and runs
///      `react_loop_invoke` (so the controller's own session stream stays
///      clean - it only ever carries `ControllerOutputChunk`s, never raw
///      LLM/tool frames),
///   3. emits a single `task_completion` (or `task_failed`) chunk that the
///      scheduler writes to the controller session stream.
///
/// This is the foundation that lets `JniControllerAgent.invoke` produce real
/// output on the no-matcher default path. Matchers, rails, parallel-session
/// coordination and other Cockpit extras remain a 3e gap.
pub struct ReactTaskExecutor {
    card: AgentCard,
    react_config: ReActConfig,
    task_manager: Arc<AsyncTaskManager>,
}

impl ReactTaskExecutor {
    /// 创建将 ReAct 调用接入 Controller 任务调度的执行器。
    ///
    /// `card` 和 `react_config` 用于逐任务创建 ReAct Agent；`task_manager`
    /// 应使用 Controller 提供的同一任务管理器，以便读取被调度任务的输入。
    pub fn new(
        card: AgentCard,
        react_config: ReActConfig,
        task_manager: Arc<AsyncTaskManager>,
    ) -> Self {
        Self {
            card,
            react_config,
            task_manager,
        }
    }

    /// Recover the user query from the task's `inputs` (first text DataFrame).
    async fn extract_query(&self, task_id: &str) -> String {
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        tasks
            .first()
            .and_then(|t| t.inputs.first())
            .and_then(|df| df.as_text())
            .unwrap_or("")
            .to_string()
    }
}

#[async_trait]
impl TaskExecutor for ReactTaskExecutor {
    async fn execute_ability(
        &self,
        task_id: &str,
        session: &mut Session,
    ) -> Pin<Box<dyn Stream<Item = ControllerOutputChunk> + Send>> {
        let query = self.extract_query(task_id).await;
        log::info!(
            "react_executor: execute_ability task={} query={:?}",
            task_id,
            query
        );

        // Run the ReAct loop on a throwaway session so the raw LLM/tool frames
        // it emits never interleave with the controller's chunk protocol on the
        // controller session. Reuse the controller's session_id for context
        // continuity.
        let mut agent = ReActAgent::with_config(self.card.clone(), self.react_config.clone());
        let mut react_session =
            create_agent_session(Some(session.get_session_id()), Some(self.card.id()));
        let result = agent.react_loop_invoke(&mut react_session, &query).await;
        log::info!(
            "react_executor: react_loop_invoke result_type={}",
            result
                .as_ref()
                .map(|v| v.get("result_type").and_then(|r| r.as_str()).unwrap_or("?"))
                .unwrap_or("err")
        );

        let chunk = match result {
            Ok(value) => {
                let output = value
                    .get("output")
                    .and_then(|o| o.as_str())
                    .unwrap_or("")
                    .to_string();
                ControllerOutputChunk::new(
                    0,
                    ControllerOutputPayload::task_completion(vec![DataFrame::text(&output)]),
                )
            }
            Err(e) => {
                ControllerOutputChunk::new(0, ControllerOutputPayload::task_failed(e.message()))
            }
        };

        Box::pin(futures::stream::iter(vec![chunk]))
    }

    async fn can_pause(&self, _task_id: &str, _session_id: &str) -> PauseCheckResult {
        PauseCheckResult::new(false, "ReactTaskExecutor does not support pause")
    }
    async fn pause(&self, _task_id: &str, _session_id: &str) -> bool {
        false
    }
    async fn can_cancel(&self, _task_id: &str, _session_id: &str) -> CancelCheckResult {
        CancelCheckResult::new(false, "ReactTaskExecutor does not support cancel")
    }
    async fn cancel(&self, _task_id: &str, _session_id: &str) -> bool {
        false
    }
}
