use super::mcp_task_read::McpTaskRead;
use super::*;
use crate::tools::mcp::task::{
    mcp_task_json_rpc::parse_task_state, McpTaskState, McpTaskStatus, McpTaskStatusMessages,
};

pub(super) struct McpTaskPoller<'a> {
    pub read: McpTaskRead<'a>,
    pub id: String,
    pub working_text: &'a str,
}
pub(super) fn unwrap_task(reply: Value) -> Value {
    if let Some(task) = reply.get("task") {
        task.clone()
    } else {
        reply
    }
}

impl McpTaskPoller<'_> {
    pub(super) async fn follow(&self, mut task: Value) -> RpcResult<()> {
        let mut first = true;
        loop {
            if text(&task, "taskId") != self.id {
                return Err(RpcFailure::invalid("task id changed"));
            }
            let state =
                parse_task_state(&task).map_err(|_| RpcFailure::invalid("invalid task state"))?;
            match state.status {
                McpTaskStatus::Cancelled => {
                    self.read
                        .attempt
                        .report(ReportKind::Cancelled, task, None, false);
                    return Ok(());
                }
                McpTaskStatus::Working => {}
                _ => return self.finish(task, state).await,
            }
            let message = state.status_message.as_deref().unwrap_or_default();
            let active = text(&task, "status").eq_ignore_ascii_case("working")
                && !message.eq_ignore_ascii_case("QUEUED")
                && McpTaskStatusMessages::should_publish_working_progress(message);
            let advertised =
                task.get("pollInterval").is_some() || task.get("pollIntervalMs").is_some();
            if active {
                self.read.attempt.report(
                    ReportKind::Working,
                    task,
                    Some(self.working_text.to_string()),
                    true,
                );
            } else {
                self.read
                    .attempt
                    .report(ReportKind::Control, task, None, false);
            }
            let delay = if advertised {
                state.poll_interval_ms
            } else {
                150
            };
            if !first || advertised {
                self.pause(delay).await?;
            }
            first = false;
            task = self.get().await?;
            if task.as_object().is_some_and(|m| m.is_empty()) {
                self.pause(delay).await?;
                task = self.get().await?;
            }
        }
    }
    async fn get(&self) -> RpcResult<Value> {
        self.read
            .fetch("tasks/get", json!({"taskId":self.id}))
            .await
            .map(unwrap_task)
    }
    async fn pause(&self, interval: u64) -> RpcResult<()> {
        let left = self.read.attempt.remaining()?;
        let delay = Duration::from_millis(interval.max(10));
        tokio::time::sleep(left.min(delay)).await;
        if delay >= left {
            return Err(RpcFailure::timeout(SendEvidence::Unknown));
        }
        Ok(())
    }
    fn related(&self, body: &Value) -> bool {
        body.as_object().is_some_and(|m| !m.is_empty())
            && body.get("taskId").is_none_or(|v| v == &self.id)
    }
    async fn finish(&self, task: Value, state: McpTaskState) -> RpcResult<()> {
        let mut failed = state.status == McpTaskStatus::Failed;
        let choice = state.pending_user_choice == Some(true);
        let question = choice || state.status == McpTaskStatus::InputRequired;
        let response = self
            .read
            .fetch("tasks/result", json!({"taskId":self.id}))
            .await;
        let mut body = match response {
            Ok(value) if self.related(&value) => value,
            _ if self.related(&task["result"]) => task["result"].clone(),
            _ if failed || question => json!({}),
            Err(error) => return Err(error),
            _ => return Err(RpcFailure::invalid("missing or unrelated task result")),
        };
        failed |= body["isError"] == true;
        if failed || question {
            body["taskId"] = json!(self.id);
            if let Some(message) = state.status_message {
                body["statusMessage"] = json!(message);
            }
            for key in ["inputRequests", "error"] {
                if let Some(field) = task.get(key) {
                    body[key] = field.clone();
                }
            }
            if choice {
                body["pending_user_choice"] = json!(true);
            }
        }
        let kind = if failed {
            ReportKind::Failed
        } else if question {
            ReportKind::NeedsInput
        } else {
            ReportKind::Completed
        };
        self.read.attempt.report(kind, body, None, true);
        Ok(())
    }
}
