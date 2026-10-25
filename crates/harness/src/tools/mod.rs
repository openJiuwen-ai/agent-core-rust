pub mod artifact;
pub mod files;
pub mod memory;
pub mod process;
use crate::{
    runtime::*,
    services::workspace::{check, error},
};
use async_trait::async_trait;
use openjiuwen_core::tools::ToolCard;
use serde_json::{json, Value};
use std::{path::Path, sync::Arc};
pub struct CodingTool {
    card: ToolCard,
    files: files::FileService,
    processes: process::ProcessService,
    lsp: Option<crate::services::lsp::LspService>,
}
impl CodingTool {
    pub fn all(files: files::FileService, processes: process::ProcessService) -> Vec<Arc<Self>> {
        let string = json!({"type":"string"});
        [
            ("artifact_read","Read an immutable output artifact by byte offset",json!({"reference":{"type":"object"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":16384}}),vec!["reference"]),
            ("file_read","Read bounded UTF-8 lines and content version. Pass path for one file, or files to read several in one call (max 20; 64 KB of content total). Each entry reports its own error, so one missing file does not fail the batch.",json!({"path":string,"files":{"type":"array","items":string,"maxItems":20},"start":{"type":"integer","minimum":1},"lines":{"type":"integer","minimum":1},"limit":{"type":"integer","minimum":1}}),vec![]),
            ("file_write","Create a new file by omitting expected_version or passing an empty string. Both are create-only and cannot overwrite an existing file. To replace an existing file, first file_read and pass its exact version as expected_version. Wildcards are not supported.",json!({"path":string,"content":string,"expected_version":{"type":"string","description":"Exact version returned by file_read for overwriting. Omit or use an empty string for create-only; never use a wildcard."}}),vec!["path","content"]),
            ("file_edit","Replace one exact occurrence after version validation",json!({"path":string,"expected_version":string,"old":string,"new":string}),vec!["path","expected_version","old","new"]),
            ("shell","Run an explicitly authorized shell command in this run's workspace",json!({"command":string}),vec!["command"]),
        ].into_iter().map(|(name,description,properties,required)|Arc::new(Self {card:ToolCard::new(name,name,description).with_params(json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})),files:files.clone(),processes:processes.clone(),lsp:None})).collect()
    }
    pub fn all_with_lsp(
        files: files::FileService,
        processes: process::ProcessService,
        lsp: crate::services::lsp::LspService,
    ) -> Vec<Arc<Self>> {
        let mut tools = Self::all(files, processes);
        for tool in &mut tools {
            Arc::get_mut(tool).unwrap().lsp = Some(lsp.clone());
        }
        tools
    }
    pub fn with_lsp(mut self, lsp: crate::services::lsp::LspService) -> Self {
        self.lsp = Some(lsp);
        self
    }
    pub fn card(&self) -> &ToolCard {
        &self.card
    }
}
fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| error(ErrorKind::InvalidInput, "missing string argument"))
}
#[async_trait]
impl ContextualTool for CodingTool {
    fn name(&self) -> &str {
        self.card.name()
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, args: Value) -> Result<Value> {
        check(ctx)?;
        validate_args(&self.card.input_params, &args)?;
        if !ctx.allowed_tools.contains(self.name()) {
            return Err(error(
                ErrorKind::InvalidInput,
                "tool forbidden by execution policy",
            ));
        }
        let value = match self.name() {
            "artifact_read" => {
                self.files.workspace.snapshot(ctx)?;
                let reference: artifact::ArtifactRef =
                    serde_json::from_value(args["reference"].clone()).map_err(|_| {
                        error(ErrorKind::InvalidInput, "invalid artifact reference")
                    })?;
                let offset = args["offset"].as_u64().unwrap_or(0);
                let limit = args["limit"].as_u64().unwrap_or(16384) as usize;
                if limit > 16384 {
                    return Err(error(
                        ErrorKind::InvalidInput,
                        "artifact model page exceeds budget",
                    ));
                }
                let bytes = artifact::read(ctx, &reference, offset, limit)?;
                Ok(
                    json!({"content":String::from_utf8_lossy(&bytes),"next_offset":offset+bytes.len() as u64,"eof":offset+bytes.len() as u64>=reference.bytes,"encoding":"utf-8-lossy","byte_count":bytes.len()}),
                )
            }
            "file_read" => {
                let start = args.get("start").and_then(Value::as_u64).unwrap_or(1) as usize;
                let lines = args.get("lines").and_then(Value::as_u64).unwrap_or(200) as usize;
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(16384) as usize;
                if let Some(Value::Array(items)) = args.get("files") {
                    if args.get("path").is_some() {
                        return Err(error(
                            ErrorKind::InvalidInput,
                            "give either path or files, not both",
                        ));
                    }
                    let paths: Vec<&str> = items
                        .iter()
                        .map(Value::as_str)
                        .collect::<Option<_>>()
                        .ok_or_else(|| {
                            error(ErrorKind::InvalidInput, "file path must be a string")
                        })?;
                    Ok(json!({
                        "files": self.files.read_many(ctx, &paths, start, lines, limit)?
                    }))
                } else {
                    let path = args.get("path").and_then(Value::as_str).ok_or_else(|| {
                        error(ErrorKind::InvalidInput, "file_read needs path or files")
                    })?;
                    serde_json::to_value(self.files.read(ctx, Path::new(path), start, lines, limit)?)
                }
            }
            "file_write" => serde_json::to_value(self.files.write(
                ctx,
                Path::new(string(&args, "path")?),
                string(&args, "content")?,
                args.get("expected_version").and_then(Value::as_str),
            )?),
            "file_edit" => serde_json::to_value(self.files.edit(
                ctx,
                Path::new(string(&args, "path")?),
                string(&args, "expected_version")?,
                string(&args, "old")?,
                string(&args, "new")?,
            )?),
            "shell" => serde_json::to_value(
                self.processes
                    .run(
                        ctx,
                        process::ProcessRequest::argv(
                            "/bin/sh",
                            vec!["-c".into(), string(&args, "command")?.into()],
                            ctx.workspace.cwd.clone(),
                        ),
                        None,
                    )
                    .await?,
            ),
            _ => return Err(error(ErrorKind::Unsupported, "unknown coding tool")),
        };
        let mut value = value.map_err(|_| error(ErrorKind::Storage, "result encoding failed"))?;
        if matches!(self.name(), "file_write" | "file_edit") {
            if let Some(lsp) = &self.lsp {
                let path = Path::new(string(&value, "path")?);
                let status = match lsp.sync_file(ctx, path).await {
                    Ok(versions) => json!({"synced":true,"documents":versions}),
                    Err(e) => json!({"synced":false,"error":e.kind}),
                };
                value["lsp"] = status;
            }
        }
        Ok(value)
    }
    async fn cancel_and_wait(&self, ctx: &ToolExecutionContext, _call_id: &str) -> Result<()> {
        self.processes.quiesce(&ctx.identity).await?;
        if let Some(lsp) = &self.lsp {
            lsp.quiesce(&ctx.identity).await?;
        }
        Ok(())
    }
}
pub mod services;

/// Validate the subset of JSON Schema emitted by the built-in B tool cards.
/// Remote MCP schemas remain the remote server's protocol contract.
pub(crate) fn validate_args(schema: &Value, value: &Value) -> Result<()> {
    let valid = match schema["type"].as_str() {
        Some("object") => value.is_object(),
        Some("string") => value.is_string(),
        Some("integer") => value.as_u64().is_some(),
        Some("boolean") => value.is_boolean(),
        Some("array") => value.is_array(),
        _ => true,
    };
    if !valid {
        return Err(error(
            ErrorKind::InvalidInput,
            "tool argument type mismatch",
        ));
    }
    if let Some(values) = schema["enum"].as_array() {
        if !values.contains(value) {
            return Err(error(
                ErrorKind::InvalidInput,
                "invalid tool argument option",
            ));
        }
    }
    if let Some(n) = value.as_u64() {
        if schema["minimum"].as_u64().is_some_and(|m| n < m)
            || schema["maximum"].as_u64().is_some_and(|m| n > m)
        {
            return Err(error(
                ErrorKind::InvalidInput,
                "tool argument outside limits",
            ));
        }
    }
    if let Some(values) = value.as_array() {
        if let Some(items) = schema.get("items") {
            for value in values {
                validate_args(items, value)?;
            }
        }
    }
    if let Some(values) = value.as_object() {
        if let Some(required) = schema["required"].as_array() {
            for field in required {
                if !values.contains_key(field.as_str().unwrap_or("")) {
                    return Err(error(
                        ErrorKind::InvalidInput,
                        "required tool argument missing",
                    ));
                }
            }
        }
        for (key, value) in values {
            if let Some(field) = schema["properties"].get(key) {
                validate_args(field, value)?;
            } else if schema["additionalProperties"] == Value::Bool(false) {
                return Err(error(ErrorKind::InvalidInput, "unknown tool argument"));
            }
        }
    }
    Ok(())
}
