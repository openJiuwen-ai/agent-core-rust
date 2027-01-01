//! 工具阶段从原始调用读取元数据，不引用当前前台输入。
use super::{
    super::session_api::*,
    effect::Projection,
    hook_dispatch::{notification, HookDispatch},
    values::Invocation,
};
use std::sync::Arc;

pub(super) struct ToolDispatch {
    pub(super) legacy: Arc<dyn Tools>,
    hooks: Arc<HookDispatch>,
    stage: Option<Arc<dyn StageTools>>,
}

impl ToolDispatch {
    pub(super) fn new(legacy: Arc<dyn Tools>, hooks: Arc<HookDispatch>) -> Self {
        let stage = legacy.stage_tools();
        Self {
            legacy,
            hooks,
            stage,
        }
    }

    fn context<P>(&self, call: &Invocation, live: Live, payload: P) -> HookContext<P> {
        self.hooks.context(
            &call.identity.scope,
            call.identity.generation,
            &call.attributes,
            live,
            payload,
        )
    }

    pub(super) async fn before_tool_call(
        &self,
        call: &Invocation,
        execution: &Execution,
        live: Live,
    ) -> PortResult<PreparedCall> {
        let Some(stage) = &self.stage else {
            return self.legacy.before_tool_call(execution, live).await;
        };
        stage
            .before_tool_call(self.context(
                call,
                live,
                ToolStart {
                    execution: execution.clone(),
                },
            ))
            .await
    }

    pub(super) async fn after_tool_call(
        &self,
        task: &Projection,
        execution: &Execution,
        fact: Report,
        live: Live,
    ) -> PortResult<(Report, ToolEffects)> {
        let Some(stage) = &self.stage else {
            return self.legacy.after_tool_call(execution, fact, live).await;
        };
        let payload = ToolEnd {
            execution: execution.clone(),
            fact,
            projection_id: task.id,
        };
        stage
            .after_tool_call(self.context(&task.call, live, payload))
            .await
    }

    pub(super) async fn on_tool_exception(
        &self,
        call: &Invocation,
        execution: &Execution,
        evidence: SendEvidence,
        reason: &str,
    ) {
        let Some(stage) = &self.stage else {
            return self
                .legacy
                .on_tool_exception(execution, evidence, reason)
                .await;
        };
        let payload = ToolFaultInfo {
            execution: execution.clone(),
            evidence,
            reason: reason.into(),
        };
        stage
            .on_tool_exception(self.context(call, notification(), payload))
            .await
    }

    pub(super) fn confirm(
        &self,
        task: &Projection,
        execution: Execution,
        effects: ToolEffects,
        live: Live,
    ) -> PortResult<()> {
        let Some(stage) = &self.stage else {
            return self.legacy.confirm(
                &execution,
                &task.fact.delivery_id,
                task.fact.version,
                effects,
            );
        };
        let payload = ToolConfirm {
            execution,
            delivery: task.fact.delivery_id.clone(),
            version: task.fact.version,
            projection_id: task.id,
            effects,
        };
        stage.confirm(self.context(&task.call, live, payload))
    }

    pub(super) fn revoke(&self, task: &Projection, execution: Execution) {
        if let Some(stage) = &self.stage {
            stage.revoke(ToolRevocation {
                execution,
                delivery: task.fact.delivery_id.clone(),
                version: task.fact.version,
                projection_id: task.id,
            });
        }
    }

    pub(super) fn release_group(&self, id: &str) {
        if let Some(stage) = &self.stage {
            stage.release_group(id);
        }
    }
}
