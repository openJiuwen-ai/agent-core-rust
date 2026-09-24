//! Run-local bridge for the existing ReAct invoke and stream entry points.
use crate::{
    runtime::{ErrorKind, HarnessRailFactory, Result, RuntimeError, ToolExecutionContext},
    subagents::ModelCallBudget,
};
use openjiuwen_core::single_agent::{
    agent_callback_manager::AgentCallback,
    base::BaseAgent,
    rail::{AgentCallbackContext, AgentCallbackEvent, InvokeInputs},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// Install once per invocation on both parent and child agents. Counts logical
/// model calls before dispatch, not tokens or provider-internal HTTP retries.
/// Native force-finish is reported as a typed error payload; a runtime adapter
/// must map it to its durable terminal state, as for other core callbacks.
pub struct ModelBudgetCallback {
    budget: ModelCallBudget,
    context: ToolExecutionContext,
    invoked: AtomicBool,
    marker: String,
}

#[derive(Clone)]
pub struct ModelBudgetRailFactory {
    budget: ModelCallBudget,
}

impl ModelBudgetRailFactory {
    pub fn new(budget: ModelCallBudget) -> Self {
        Self { budget }
    }
}

impl HarnessRailFactory for ModelBudgetRailFactory {
    fn install(
        &self,
        context: &ToolExecutionContext,
        agent: &mut openjiuwen_core::single_agent::react_agent::ReActAgent,
    ) -> Result<()> {
        Arc::new(ModelBudgetCallback::new(
            self.budget.clone(),
            context.clone(),
        ))
        .install(agent)
    }
}
impl ModelBudgetCallback {
    pub fn new(budget: ModelCallBudget, context: ToolExecutionContext) -> Self {
        Self {
            budget,
            context,
            invoked: AtomicBool::new(false),
            marker: uuid::Uuid::new_v4().to_string(),
        }
    }
    pub fn install(self: Arc<Self>, agent: &mut dyn BaseAgent) -> Result<()> {
        if agent.card().id() != self.context.identity.agent_id {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "budget agent mismatch",
            ));
        }
        agent.register_callback(AgentCallbackEvent::BeforeInvoke, self.clone(), 0);
        agent.register_callback(AgentCallbackEvent::BeforeModelCall, self, 0);
        Ok(())
    }
    fn check(&self, ctx: &mut AgentCallbackContext<'_>) -> Result<()> {
        if self.context.cancel.is_cancelled() {
            return Err(RuntimeError::new(
                ErrorKind::Cancelled,
                "model run cancelled",
            ));
        }
        if self
            .context
            .deadline
            .is_some_and(|d| d <= tokio::time::Instant::now())
        {
            return Err(RuntimeError::new(
                ErrorKind::Deadline,
                "model deadline expired",
            ));
        }
        match ctx.event {
            Some(AgentCallbackEvent::BeforeInvoke) => {
                let inputs: InvokeInputs =
                    serde_json::from_value(ctx.inputs.clone()).map_err(|_| {
                        RuntimeError::new(ErrorKind::InvalidInput, "invalid invoke inputs")
                    })?;
                if inputs.conversation_id.as_deref() != Some(&self.context.identity.session_id)
                    || self.invoked.swap(true, Ordering::SeqCst)
                {
                    return Err(RuntimeError::new(
                        ErrorKind::Conflict,
                        "budget callback session mismatch or reused invocation",
                    ));
                }
                ctx.extra
                    .insert("coding.model_budget.run".into(), self.marker.clone().into());
            }
            Some(AgentCallbackEvent::BeforeModelCall) => {
                if ctx
                    .extra
                    .get("coding.model_budget.run")
                    .and_then(|v| v.as_str())
                    != Some(&self.marker)
                {
                    return Err(RuntimeError::new(ErrorKind::Conflict, "missing run budget"));
                }
                self.budget
                    .charge(&self.context.identity, &uuid::Uuid::new_v4().to_string(), 1)?;
            }
            _ => {}
        }
        Ok(())
    }
}
#[async_trait::async_trait]
impl AgentCallback for ModelBudgetCallback {
    async fn fire(&self, _: &AgentCallbackContext<'_>) {}
    async fn fire_mut(&self, ctx: &mut AgentCallbackContext<'_>) {
        if let Err(error) = self.check(ctx) {
            ctx.request_force_finish(serde_json::json!({"error":{"kind":error.kind,"message":error.message,"retriable":error.retriable}}));
        }
    }
}
