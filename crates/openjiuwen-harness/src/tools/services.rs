//! Model-facing adapters for B services. Register cards and instances with A's durable executor.
use crate::{
    runtime::*,
    services::git::GitService,
    services::lsp::LspSession,
    services::search::{SearchMode, SearchRequest, SearchService},
    services::skills::SkillsService,
    services::workspace::error,
    services::worktree::WorktreeService,
};
use async_trait::async_trait;
use openjiuwen_core::foundation::tool::tool_card::ToolCard;
use serde_json::{json, Value};
use std::{path::Path, sync::Arc};
#[derive(Clone)]
pub enum Service {
    Search(SearchService),
    Git(GitService),
    Worktree(WorktreeService),
    Skills(SkillsService),
    Lsp(Arc<LspSession>),
}
pub struct ServiceTool {
    service: Service,
    card: ToolCard,
}
impl ServiceTool {
    pub fn all(service: Service) -> Vec<Arc<Self>> {
        let string = json!({"type":"string"});
        let specs = match &service {
            Service::Search(_) => vec![
                (
                    "search",
                    json!({"request":{"type":"object","properties":{
                        "mode":{"type":"string","enum":["files","matches","count"]},
                        "path":string,"query":{"type":["string","null"]},
                        "fixed":{"type":"boolean"},"case_sensitive":{"type":"boolean"},
                        "include":{"type":"array","items":string},"exclude":{"type":"array","items":string},
                        "hidden":{"type":"boolean"},"ignored":{"type":"boolean"},
                        "context":{"type":"integer","minimum":0},"max_results":{"type":"integer","minimum":1},
                        "max_bytes":{"type":"integer","minimum":1},"max_file_bytes":{"type":"integer","minimum":1},
                        "timeout_ms":{"type":"integer","minimum":1}
                    },"additionalProperties":false}}),
                    vec!["request"],
                ),
                (
                    "file_list",
                    json!({"path":string,"include":{"type":"array","items":string},"hidden":{"type":"boolean"},"ignored":{"type":"boolean"},"limit":{"type":"integer"}}),
                    vec!["path"],
                ),
            ],
            Service::Git(_) => vec![
                ("git_status", json!({}), vec![]),
                (
                    "git_diff",
                    json!({"staged":{"type":"boolean"},"path":string}),
                    vec![],
                ),
                ("git_log", json!({"limit":{"type":"integer"}}), vec![]),
                ("git_show", json!({"commit":string}), vec!["commit"]),
                ("git_baseline", json!({}), vec![]),
            ],
            Service::Worktree(_) => vec![
                (
                    "worktree_create",
                    json!({"path":string,"commit":string,"branch":string}),
                    vec!["path", "commit"],
                ),
                ("worktree_recover", json!({"lease":string}), vec!["lease"]),
                ("worktree_remove", json!({"lease":string}), vec!["lease"]),
            ],
            Service::Skills(_) => vec![
                ("skills_list", json!({}), vec![]),
                (
                    "skill_read",
                    json!({"name":string,"revision":string}),
                    vec!["name", "revision"],
                ),
                (
                    "skill_resources",
                    json!({"name":string,"revision":string}),
                    vec!["name", "revision"],
                ),
                (
                    "skill_resource_read",
                    json!({"name":string,"revision":string,"path":string,"resource_revision":string}),
                    vec!["name", "revision", "path", "resource_revision"],
                ),
            ],
            Service::Lsp(_) => vec![
                (
                    "lsp_query",
                    json!({"kind":{"type":"string","enum":["definition","references","hover","symbol"]},"path":string,"line":{"type":"integer","minimum":0},"character":{"type":"integer","minimum":0}}),
                    vec!["kind", "path"],
                ),
                ("lsp_diagnostics", json!({}), vec![]),
            ],
        };
        specs.into_iter().map(|(name,properties,required)|Arc::new(Self{service:service.clone(),card:ToolCard::new(name,name,name).with_params(json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}))})).collect()
    }
    /// Return the stable model schemas for a service without exposing its
    /// concrete tool adapters to product-level wrappers.
    pub fn schemas(
        service: &Service,
    ) -> Vec<openjiuwen_core::foundation::tool::tool_info::ToolInfo> {
        Self::all(service.clone())
            .into_iter()
            .map(|tool| tool.card().tool_info())
            .collect()
    }
    pub fn card(&self) -> &ToolCard {
        &self.card
    }
}
fn s<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key]
        .as_str()
        .ok_or_else(|| error(ErrorKind::InvalidInput, "missing tool argument"))
}
fn output(v: impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(v).map_err(|_| error(ErrorKind::Storage, "result serialization failed"))
}
#[async_trait]
impl ContextualTool for ServiceTool {
    fn name(&self) -> &str {
        self.card.name()
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, args: Value) -> Result<Value> {
        crate::services::workspace::check(ctx)?;
        super::validate_args(&self.card.input_params, &args)?;
        if !ctx.allowed_tools.contains(self.name()) {
            return Err(error(
                ErrorKind::InvalidInput,
                "tool forbidden by execution policy",
            ));
        }
        match &self.service {
            Service::Search(service) => {
                let request = if self.name() == "search" {
                    serde_json::from_value(args["request"].clone())
                        .map_err(|_| error(ErrorKind::InvalidInput, "invalid search request"))?
                } else {
                    SearchRequest {
                        mode: SearchMode::Files,
                        path: s(&args, "path")?.into(),
                        include: serde_json::from_value(
                            args.get("include").cloned().unwrap_or(json!([])),
                        )
                        .map_err(|_| error(ErrorKind::InvalidInput, "invalid glob list"))?,
                        hidden: args["hidden"].as_bool().unwrap_or(false),
                        ignored: args["ignored"].as_bool().unwrap_or(false),
                        max_results: args["limit"].as_u64().unwrap_or(200) as usize,
                        ..Default::default()
                    }
                };
                output(service.search(ctx, request).await?)
            }
            Service::Git(service) => match self.name() {
                "git_status" => output(service.status(ctx).await?),
                "git_diff" => output(
                    service
                        .diff(
                            ctx,
                            args["staged"].as_bool().unwrap_or(false),
                            args["path"].as_str().map(Into::into),
                        )
                        .await?,
                ),
                "git_log" => output(
                    service
                        .log(ctx, args["limit"].as_u64().unwrap_or(20) as usize)
                        .await?,
                ),
                "git_show" => output(service.show(ctx, s(&args, "commit")?).await?),
                _ => output(service.save_baseline(ctx).await?),
            },
            Service::Worktree(service) => match self.name() {
                "worktree_create" => output(
                    service
                        .create_branch(
                            ctx,
                            Path::new(s(&args, "path")?),
                            s(&args, "commit")?,
                            args["branch"].as_str(),
                        )
                        .await?,
                ),
                "worktree_recover" => output(service.recover(ctx, s(&args, "lease")?)?),
                _ => {
                    service.remove(ctx, s(&args, "lease")?).await?;
                    Ok(json!({"removed":true}))
                }
            },
            Service::Skills(service) => {
                if self.name() == "skills_list" {
                    output(service.discover(ctx)?)
                } else if self.name() == "skill_resources" {
                    output(service.resources(ctx, s(&args, "name")?, s(&args, "revision")?)?)
                } else if self.name() == "skill_resource_read" {
                    output(service.read_resource(
                        ctx,
                        s(&args, "name")?,
                        s(&args, "revision")?,
                        s(&args, "path")?,
                        s(&args, "resource_revision")?,
                    )?)
                } else {
                    output(service.read(ctx, s(&args, "name")?, s(&args, "revision")?)?)
                }
            }
            Service::Lsp(service) => {
                if self.name() == "lsp_diagnostics" {
                    output(service.diagnostics(ctx)?)
                } else {
                    service
                        .query(
                            ctx,
                            s(&args, "kind")?,
                            Path::new(s(&args, "path")?),
                            args["line"].as_u64().unwrap_or(0) as u32,
                            args["character"].as_u64().unwrap_or(0) as u32,
                        )
                        .await
                }
            }
        }
    }
    async fn cancel_and_wait(&self, ctx: &ToolExecutionContext, _call: &str) -> Result<()> {
        match &self.service {
            Service::Search(s) => s.quiesce(&ctx.identity).await,
            Service::Git(s) => s.process.quiesce(&ctx.identity).await,
            Service::Worktree(s) => s.git.process.quiesce(&ctx.identity).await,
            Service::Skills(_) => Ok(()),
            Service::Lsp(s) => s.cancel_for(ctx).await,
        }
    }
}
