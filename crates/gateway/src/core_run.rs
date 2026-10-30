//! Core construction and single-run helpers; no background execution ownership.
use crate::{model::*, Error, Result};
use openjiuwen_core::{
    agents::runtime::{
        self,
        react::{ReactAgentFactory, ReactRuntime, ReactRuntimeConfig},
        store::SessionStore,
        AgentRuntime, Cancellation, ContextualTool, ExecutionSnapshot, RunState,
        ToolExecutionContext, ToolGate, WorkspaceBinding,
    },
    tools::ToolInfo,
};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    Chat,
    Cron,
}
pub trait GatewayPolicy: Send + Sync {
    /// Check current business authorization for both execution and delivery.
    fn check_binding(&self, binding: &Binding) -> Result<()>;
    fn allowed_tools(&self, binding: &Binding, kind: RunKind) -> Result<BTreeSet<String>>;
}
#[derive(Clone)]
pub struct RegisteredTool {
    pub tool: Arc<dyn ContextualTool>,
    pub schema: ToolInfo,
}
#[derive(Clone)]
pub struct CoreDeps {
    pub store: Arc<dyn SessionStore>,
    pub factory: Arc<dyn ReactAgentFactory>,
    pub gate: Arc<dyn ToolGate>,
    pub workspace: WorkspaceBinding,
    pub tools: Vec<RegisteredTool>,
    pub policy: Arc<dyn GatewayPolicy>,
    pub config: ReactRuntimeConfig,
    /// Optional device-wide capacity permit shared by both callers.
    pub capacity: Option<Arc<tokio::sync::Semaphore>>,
}
impl CoreDeps {
    pub fn validate_scheduled_policy(&self, binding: &Binding) -> Result<()> {
        self.policy.check_binding(binding)?;
        let allowed = self.policy.allowed_tools(binding, RunKind::Cron)?;
        if allowed.iter().any(|name| name.starts_with("schedule_"))
            || allowed
                .iter()
                .any(|n| !self.tools.iter().any(|t| t.tool.name() == n))
        {
            return Err(Error::Denied(
                "Cron policy grants scheduling or unregistered tools".into(),
            ));
        }
        Ok(())
    }
    pub fn build_runtime(&self, work: &WorkItem, extra: &[RegisteredTool]) -> Result<ReactRuntime> {
        self.policy.check_binding(&work.binding)?;
        let kind = if matches!(work.source, WorkSource::Inbox { .. }) {
            RunKind::Chat
        } else {
            RunKind::Cron
        };
        let allowed = self.policy.allowed_tools(&work.binding, kind)?;
        if kind == RunKind::Cron && allowed.iter().any(|name| name.starts_with("schedule_")) {
            return Err(Error::Denied("Cron cannot manage schedules".into()));
        }
        let mut registered = self.tools.clone();
        if kind == RunKind::Chat {
            registered.extend_from_slice(extra);
        }
        if allowed
            .iter()
            .any(|n| !registered.iter().any(|t| t.tool.name() == n))
        {
            return Err(Error::Invalid("policy grants an unregistered tool".into()));
        }
        let context = ToolExecutionContext {
            identity: work.identity.clone(),
            workspace: self.workspace.clone(),
            allowed_tools: allowed,
            deadline: None,
            cancel: Cancellation::default(),
            events: None,
        };
        Ok(ReactRuntime::new(
            context,
            self.store.clone(),
            self.factory.clone(),
            self.gate.clone(),
            registered.iter().map(|t| t.tool.clone()).collect(),
            registered.iter().map(|t| t.schema.clone()).collect(),
            self.config.clone(),
        )?)
    }
}
/// Run one claimed item in the caller's worker; the Host still owns lifecycle.
pub(crate) async fn execute_work(
    core: &CoreDeps,
    work: &WorkItem,
    extra: &[RegisteredTool],
) -> Result<ExecutionSnapshot> {
    let _permit = if let Some(capacity) = &core.capacity {
        Some(
            capacity
                .acquire()
                .await
                .map_err(|_| Error::Service("capacity closed".into()))?,
        )
    } else {
        None
    };
    let runtime = core.build_runtime(work, extra)?;
    Ok(runtime
        .start(
            work.identity.clone(),
            serde_json::json!({"query": work.prompt}),
        )
        .await?)
}

pub(crate) fn snapshot_result(
    s: &ExecutionSnapshot,
) -> (WorkStatus, Option<String>, Option<String>) {
    match s.state {
        RunState::Completed => {
            let text = s
                .messages
                .iter()
                .rev()
                .find(|m| m.role == "assistant" && !m.content_str().is_empty())
                .map(|m| m.content_str())
                .unwrap_or_else(|| "任务执行完成".into());
            (WorkStatus::Completed, Some(text), None)
        }
        RunState::Failed | RunState::Cancelled => (
            WorkStatus::Failed,
            None,
            Some(format!("Core state: {:?}", s.state)),
        ),
        _ => (
            WorkStatus::NeedsReview,
            None,
            Some(format!("Core state requires Host action: {:?}", s.state)),
        ),
    }
}
pub(crate) fn tool_error(e: Error) -> runtime::RuntimeError {
    runtime::RuntimeError::new(runtime::ErrorKind::Tool, e.to_string())
}
