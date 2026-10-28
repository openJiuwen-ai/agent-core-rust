//! Agent-facing schedule creation tool, bound to the current trusted chat run.
use crate::{
    core_run::{tool_error, RegisteredTool},
    cron::JobService,
    model::JobSpec,
};
use async_trait::async_trait;
use openjiuwen_core::{
    agents::runtime::{self, ContextualTool, ToolExecutionContext},
    tools::ToolInfo,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct ScheduleCreateTool {
    jobs: Arc<JobService>,
}
impl ScheduleCreateTool {
    pub fn new(jobs: Arc<JobService>) -> Self {
        Self { jobs }
    }
    pub fn registered(jobs: Arc<JobService>) -> RegisteredTool {
        let schema = json!({
            "type": "object", "additionalProperties": false,
            "required": ["schedule", "prompt"],
            "properties": {
                "schedule": {
                    "type": "object", "additionalProperties": false,
                    "required": ["expression", "timezone"],
                    "properties": {
                        "expression": {"type": "string", "description": "Five fields, e.g. 0 10 * * 1-5; weekdays 0=Sunday"},
                        "timezone": {"type": "string", "description": "IANA name, e.g. Asia/Shanghai"}
                    }
                },
                "prompt": {"type": "string"}
            }
        });
        RegisteredTool {
            tool: Arc::new(Self::new(jobs)),
            schema: ToolInfo::new("schedule_create",
                "Save a scheduled task without executing it. Owner and reply target come from trusted Host bindings.", schema),
        }
    }
}
#[async_trait]
impl ContextualTool for ScheduleCreateTool {
    fn name(&self) -> &str {
        "schedule_create"
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, mut args: Value) -> runtime::Result<Value> {
        // Core may attach a trusted call identifier. It is not a business field.
        if let Some(o) = args.as_object_mut() {
            o.remove("_ojw_host_tool_call_id");
        }
        let spec: JobSpec = serde_json::from_value(args).map_err(|e| tool_error(e.into()))?;
        let binding = self
            .jobs
            .binding_for_run(&ctx.identity)
            .map_err(tool_error)?;
        let key = serde_json::to_string(&(&ctx.identity.run_id, &spec))
            .map_err(|e| tool_error(e.into()))?;
        let job = self.jobs.create(spec, binding, key).map_err(tool_error)?;
        Ok(
            json!({"job_id":job.id,"status":"created","next_fire":job.next_fire,"timezone":job.spec.schedule.timezone}),
        )
    }
}
