//! Agent-facing schedule tools, bound to the current trusted chat run.
use crate::{
    core_run::{tool_error, RegisteredTool},
    cron::JobService,
    model::{Binding, Job, JobSpec},
    Error, Result,
};
use async_trait::async_trait;
use openjiuwen_core::{
    agents::runtime::{self, ContextualTool, ToolExecutionContext},
    tools::ToolInfo,
};
use serde::Deserialize;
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
        Ok(job_view(&job, "created"))
    }
}

/// Register the complete scheduling surface in the chat Run only.
/// Owner and target are never model arguments; mutations require an observed revision.
pub fn schedule_tools(jobs: Arc<JobService>) -> Vec<RegisteredTool> {
    let mut tools = vec![ScheduleCreateTool::registered(jobs.clone())];
    for operation in [
        Operation::List,
        Operation::Get,
        Operation::Update,
        Operation::SetEnabled,
        Operation::Delete,
    ] {
        tools.push(RegisteredTool {
            tool: Arc::new(ScheduleManageTool {
                jobs: jobs.clone(),
                operation,
            }),
            schema: ToolInfo::new(
                operation.name(),
                operation.description(),
                operation.schema(),
            ),
        });
    }
    tools
}

fn job_view(job: &Job, status: &str) -> Value {
    json!({"job_id":job.id,"revision":job.revision,"enabled":job.enabled,
        "status":status,"schedule":job.spec.schedule,"prompt":job.spec.prompt,
        "next_fire":job.next_fire,"timezone":job.spec.schedule.timezone})
}

#[derive(Clone, Copy)]
enum Operation {
    List,
    Get,
    Update,
    SetEnabled,
    Delete,
}
impl Operation {
    fn name(self) -> &'static str {
        match self {
            Self::List => "schedule_list",
            Self::Get => "schedule_get",
            Self::Update => "schedule_update",
            Self::SetEnabled => "schedule_set_enabled",
            Self::Delete => "schedule_delete",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::List=>"List scheduled tasks belonging to this trusted chat. Use returned revisions for changes.",
            Self::Get=>"Read a task in this trusted chat, including its current revision.",
            Self::Update=>"Replace a task's full schedule and prompt using its current revision. Does not cancel already-created work.",
            Self::SetEnabled=>"Pause (enabled=false) or resume (enabled=true) future triggers using current revision. Existing work continues.",
            Self::Delete=>"Delete a task's future triggers using current revision. Already-created work and history are retained.",
        }
    }
    fn schema(self) -> Value {
        let mut properties = json!({"job_id":{"type":"string","minLength":1,"maxLength":512}});
        let mut required = vec!["job_id"];
        if matches!(self, Self::List) {
            properties = json!({});
            required.clear();
        }
        if matches!(self, Self::Update | Self::SetEnabled | Self::Delete) {
            properties["expected_revision"] = json!({"type":"integer","minimum":1});
            required.push("expected_revision");
        }
        if matches!(self, Self::Update) {
            properties["schedule"] = json!({"type":"object","additionalProperties":false,
                "required":["expression","timezone"],"properties":{
                    "expression":{"type":"string","description":"Five cron fields; Sunday=0"},
                    "timezone":{"type":"string","description":"IANA timezone, e.g. Asia/Shanghai"}}});
            properties["prompt"] = json!({"type":"string"});
            required.extend(["schedule", "prompt"]);
        }
        if matches!(self, Self::SetEnabled) {
            properties["enabled"] = json!({"type":"boolean"});
            required.push("enabled");
        }
        json!({"type":"object","additionalProperties":false,"required":required,"properties":properties})
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyArgs {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdArgs {
    job_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RevisionArgs {
    job_id: String,
    expected_revision: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateArgs {
    job_id: String,
    expected_revision: u64,
    schedule: crate::model::Schedule,
    prompt: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnabledArgs {
    job_id: String,
    expected_revision: u64,
    enabled: bool,
}

struct ScheduleManageTool {
    jobs: Arc<JobService>,
    operation: Operation,
}
impl ScheduleManageTool {
    fn checked_job(&self, id: &str, binding: &Binding) -> Result<Job> {
        if id.is_empty() || id.len() > 512 {
            return Err(Error::Invalid("invalid job ID".into()));
        }
        let job = self.jobs.get(id, &binding.owner)?;
        if job.binding != *binding {
            return Err(Error::Denied(
                "job belongs to a different trusted chat".into(),
            ));
        }
        Ok(job)
    }
    fn invoke_bound(&self, binding: &Binding, args: Value) -> Result<Value> {
        match self.operation {
            Operation::List => {
                let _: EmptyArgs = serde_json::from_value(args)?;
                Ok(
                    json!({"jobs":self.jobs.list(&binding.owner)?.iter().filter(|j|j.binding==*binding)
                    .map(|j|job_view(j,"found")).collect::<Vec<_>>()}),
                )
            }
            Operation::Get => {
                let a: IdArgs = serde_json::from_value(args)?;
                Ok(job_view(&self.checked_job(&a.job_id, binding)?, "found"))
            }
            Operation::Update => {
                let a: UpdateArgs = serde_json::from_value(args)?;
                self.checked_job(&a.job_id, binding)?;
                Ok(job_view(
                    &self.jobs.update(
                        &a.job_id,
                        &binding.owner,
                        a.expected_revision,
                        JobSpec {
                            schedule: a.schedule,
                            prompt: a.prompt,
                        },
                    )?,
                    "updated",
                ))
            }
            Operation::SetEnabled => {
                let a: EnabledArgs = serde_json::from_value(args)?;
                self.checked_job(&a.job_id, binding)?;
                Ok(job_view(
                    &self.jobs.set_enabled(
                        &a.job_id,
                        &binding.owner,
                        a.expected_revision,
                        a.enabled,
                    )?,
                    if a.enabled { "resumed" } else { "paused" },
                ))
            }
            Operation::Delete => {
                let a: RevisionArgs = serde_json::from_value(args)?;
                self.checked_job(&a.job_id, binding)?;
                self.jobs
                    .remove(&a.job_id, &binding.owner, a.expected_revision)?;
                Ok(json!({"job_id":a.job_id,"status":"deleted","existing_work":"retained"}))
            }
        }
    }
}
#[async_trait]
impl ContextualTool for ScheduleManageTool {
    fn name(&self) -> &str {
        self.operation.name()
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, mut args: Value) -> runtime::Result<Value> {
        if let Some(o) = args.as_object_mut() {
            o.remove("_ojw_host_tool_call_id");
        }
        let binding = self
            .jobs
            .binding_for_run(&ctx.identity)
            .map_err(tool_error)?;
        self.invoke_bound(&binding, args).map_err(tool_error)
    }
}
