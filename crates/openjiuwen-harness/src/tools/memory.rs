//! Coding memory tools: scope comes from the trusted execution context, never args.
use crate::{runtime::*, services::memory::*};
use async_trait::async_trait;
use openjiuwen_core::foundation::tool::tool_card::ToolCard;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

pub fn workspace_scope(workspace: &WorkspaceBinding) -> MemoryScope {
    MemoryScope {
        project: workspace.project_id.clone(),
        repo: workspace.repo_id.clone(),
        branch: workspace.branch.clone(),
        worktree: workspace.worktree_id.clone(),
    }
}
#[derive(Clone, Debug)]
pub struct MemoryLimits {
    pub max_top_k: usize,
    pub max_chars: usize,
    pub timeout: Duration,
}
impl Default for MemoryLimits {
    fn default() -> Self {
        Self {
            max_top_k: 8,
            max_chars: 4096,
            timeout: Duration::from_secs(5),
        }
    }
}
impl MemoryLimits {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.max_top_k == 0
            || self.max_chars == 0
            || self.timeout.is_zero()
            || tokio::time::Instant::now()
                .checked_add(self.timeout)
                .is_none()
        {
            return Err(invalid("memory limits must be positive and representable"));
        }
        Ok(())
    }
    pub(crate) fn deadline(&self, ctx: &ToolExecutionContext) -> tokio::time::Instant {
        let deadline = tokio::time::Instant::now() + self.timeout;
        ctx.deadline.map_or(deadline, |d| d.min(deadline))
    }
}
fn invalid(message: &str) -> RuntimeError {
    RuntimeError::new(ErrorKind::InvalidInput, message)
}
pub(crate) fn check_context(ctx: &ToolExecutionContext) -> Result<()> {
    if ctx.cancel.is_cancelled() {
        return Err(RuntimeError::new(
            ErrorKind::Cancelled,
            "memory operation cancelled",
        ));
    }
    if ctx
        .deadline
        .is_some_and(|d| d <= tokio::time::Instant::now())
    {
        return Err(RuntimeError::new(
            ErrorKind::Deadline,
            "run deadline exceeded",
        ));
    }
    if ctx.workspace.project_id.trim().is_empty() {
        return Err(invalid("memory requires a workspace project"));
    }
    Ok(())
}
fn args<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|_| invalid("invalid memory tool arguments"))
}
fn output(value: impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(value)
        .map_err(|_| RuntimeError::new(ErrorKind::Storage, "memory result serialization failed"))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    category: String,
    content: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditArgs {
    id: String,
    expected_version: u64,
    content: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteArgs {
    id: String,
    expected_version: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecallArgs {
    query: String,
    top_k: Option<usize>,
    max_chars: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusArgs {}

pub struct MemoryTool {
    service: Arc<dyn MemoryService>,
    card: ToolCard,
    limits: MemoryLimits,
}
impl MemoryTool {
    /// Register these cards with the model and the same instances with the durable
    /// executor. Direct calls still check the execution allowlist and cancellation.
    pub fn all(service: Arc<dyn MemoryService>, limits: MemoryLimits) -> Result<Vec<Arc<Self>>> {
        limits.validate()?;
        let string = json!({"type":"string", "minLength":1});
        let version = json!({"type":"integer", "minimum":1});
        let specs = [
            (
                "memory_write",
                "Save a project memory. Embedding failure may leave a pending revision.",
                json!({"category":string,"content":string}),
                vec!["category", "content"],
            ),
            (
                "memory_edit",
                "Edit a memory using its expected version.",
                json!({"id":string,"expected_version":version,"content":string}),
                vec!["id", "expected_version", "content"],
            ),
            (
                "memory_delete",
                "Delete a memory using its expected version.",
                json!({"id":string,"expected_version":version}),
                vec!["id", "expected_version"],
            ),
            (
                "memory_read",
                "Read a memory in the current workspace scope.",
                json!({"id":string}),
                vec!["id"],
            ),
            (
                "memory_recall",
                "Recall related project memories with source/version information.",
                json!({"query":string,"top_k":{"type":"integer","minimum":1,"maximum":limits.max_top_k},"max_chars":{"type":"integer","minimum":1,"maximum":limits.max_chars}}),
                vec!["query"],
            ),
            (
                "memory_index_status",
                "Inspect pending/ready/rebuild-required memory counts.",
                json!({}),
                vec![],
            ),
        ];
        Ok(specs.into_iter().map(|(name, description, properties, required)| Arc::new(Self {
            service: service.clone(), limits: limits.clone(),
            card: ToolCard::new(name, name, description).with_params(json!({"type":"object", "properties":properties,"required":required,"additionalProperties":false})),
        })).collect())
    }
    pub fn card(&self) -> &ToolCard {
        &self.card
    }
    async fn execute(&self, ctx: &ToolExecutionContext, input: Value) -> Result<Value> {
        let scope = workspace_scope(&ctx.workspace);
        match self.name() {
            "memory_write" => {
                let a: WriteArgs = args(input)?;
                if a.category.trim().is_empty() || a.content.trim().is_empty() {
                    return Err(invalid("empty memory content/category"));
                }
                output(
                    self.service
                        .write(scope, a.category, a.content, &ctx.cancel)
                        .await?,
                )
            }
            "memory_edit" => {
                let a: EditArgs = args(input)?;
                if a.id.trim().is_empty() || a.expected_version == 0 || a.content.trim().is_empty()
                {
                    return Err(invalid("invalid edit version/content"));
                }
                output(
                    self.service
                        .edit(&scope, &a.id, a.expected_version, a.content, &ctx.cancel)
                        .await?,
                )
            }
            "memory_delete" => {
                let a: DeleteArgs = args(input)?;
                if a.id.trim().is_empty() || a.expected_version == 0 {
                    return Err(invalid("invalid delete version"));
                }
                self.service.delete(&scope, &a.id, a.expected_version)?;
                Ok(json!({"deleted":true,"id":a.id}))
            }
            "memory_read" => {
                let a: ReadArgs = args(input)?;
                if a.id.trim().is_empty() {
                    return Err(invalid("empty memory id"));
                }
                output(self.service.read(&scope, &a.id)?)
            }
            "memory_recall" => {
                let a: RecallArgs = args(input)?;
                let top_k = a.top_k.unwrap_or(self.limits.max_top_k);
                let max_chars = a.max_chars.unwrap_or(self.limits.max_chars);
                if a.query.trim().is_empty()
                    || top_k == 0
                    || top_k > self.limits.max_top_k
                    || max_chars == 0
                    || max_chars > self.limits.max_chars
                {
                    return Err(invalid("invalid recall query/budget"));
                }
                output(
                    self.service
                        .recall(RecallRequest {
                            scope,
                            query: a.query,
                            top_k,
                            max_chars,
                            deadline: self.limits.deadline(ctx),
                            cancel: ctx.cancel.clone(),
                        })
                        .await?,
                )
            }
            "memory_index_status" => {
                let _: StatusArgs = args(input)?;
                output(self.service.index_status(&scope)?)
            }
            _ => Err(RuntimeError::new(
                ErrorKind::Unsupported,
                "unknown memory tool",
            )),
        }
    }
}
#[async_trait]
impl ContextualTool for MemoryTool {
    fn name(&self) -> &str {
        self.card.name()
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, input: Value) -> Result<Value> {
        check_context(ctx)?;
        if !ctx.allowed_tools.contains(self.name()) {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "memory tool forbidden by execution policy",
            ));
        }
        let deadline = self.limits.deadline(ctx);
        tokio::select! {
            biased;
            _ = ctx.cancel.cancelled() => Err(RuntimeError::new(ErrorKind::Cancelled, "memory operation cancelled")),
            _ = tokio::time::sleep_until(deadline) => Err(RuntimeError::new(ErrorKind::Deadline, "memory tool deadline exceeded")),
            result = self.execute(ctx, input) => { check_context(ctx)?; result }
        }
    }
}
