//! 通用 JSON HTTP 记忆适配器。后端需要实现下面这组自定义协议，不是 Mem0 的原生接口。
//!
//! - `POST /search`：请求 `{query,user_id,scope_id}`，返回 `context` 或 `results`。
//! - `POST /sync`：请求 `{user_msg,assistant_msg,user_id,scope_id,session_id}`。
//! - `POST /tool`：请求 `{name,args,user_id,scope_id,session_id}`。

use std::sync::RwLock;

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};

use super::provider::{MemoryProvider, ProviderCallContext, SystemPromptBlock};

/// `base_url` 是接口前缀，调用时追加 `/search`、`/sync` 或 `/tool`。
pub struct HttpMemoryProvider {
    name: String,
    base_url: String,
    api_key: Option<String>,
    client: reqwest::Client,
    identity: RwLock<(String, String, String)>,
    tools: Vec<Value>,
}

impl HttpMemoryProvider {
    pub fn new(name: impl Into<String>, base_url: impl Into<String>) -> Result<Self, BaseError> {
        Ok(Self {
            name: name.into(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: None,
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?,
            identity: RwLock::new((
                "__default__".into(),
                "__default__".into(),
                "__default__".into(),
            )),
            tools: vec![json!({
                "name": "external_memory_search",
                "description": "Search external durable memory.",
                "parameters": {
                    "type": "object",
                    "properties": {"query": {"type": "string"}},
                    "required": ["query"]
                }
            })],
        })
    }

    pub fn with_api_key(mut self, api_key: impl Into<String>) -> Self {
        self.api_key = Some(api_key.into());
        self
    }

    fn identity(&self, ctx: &ProviderCallContext) -> Result<(String, String, String), BaseError> {
        let stored = self
            .identity
            .read()
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?
            .clone();
        Ok((
            ctx.user_id.clone().unwrap_or(stored.0),
            ctx.scope_id.clone().unwrap_or(stored.1),
            ctx.session_id.clone().unwrap_or(stored.2),
        ))
    }

    async fn post(&self, path: &str, body: Value) -> Result<Value, BaseError> {
        let mut request = self
            .client
            .post(format!("{}{path}", self.base_url))
            .json(&body);
        if let Some(key) = &self.api_key {
            request = request.bearer_auth(key);
        }
        let response = request.send().await.map_err(|error| {
            build_error(
                StatusCode::MemoryConnectStoreExecutionError,
                error.to_string(),
            )
        })?;
        let status = response.status();
        let payload = response.json::<Value>().await.map_err(|error| {
            build_error(
                StatusCode::MemoryConnectStoreExecutionError,
                error.to_string(),
            )
        })?;
        if !status.is_success() {
            return Err(build_error(
                StatusCode::MemoryConnectStoreExecutionError,
                format!("memory service returned {status}: {payload}"),
            ));
        }
        Ok(payload)
    }
}

#[async_trait]
impl MemoryProvider for HttpMemoryProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn is_available(&self) -> bool {
        !self.base_url.is_empty()
    }

    async fn initialize(&self, ctx: &ProviderCallContext) -> Result<(), BaseError> {
        let mut identity = self
            .identity
            .write()
            .map_err(|error| build_error(StatusCode::MemoryInitError, error.to_string()))?;
        if let Some(user_id) = &ctx.user_id {
            identity.0 = user_id.clone();
        }
        if let Some(scope_id) = &ctx.scope_id {
            identity.1 = scope_id.clone();
        }
        if let Some(session_id) = &ctx.session_id {
            identity.2 = session_id.clone();
        }
        Ok(())
    }

    fn get_tool_schemas(&self) -> Vec<Value> {
        self.tools.clone()
    }

    async fn handle_tool_call(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
    ) -> Result<String, BaseError> {
        let (user_id, scope_id, session_id) = self.identity(&ProviderCallContext::new())?;
        Ok(self
            .post(
                "/tool",
                json!({
                    "name": tool_name,
                    "args": args,
                    "user_id": user_id,
                    "scope_id": scope_id,
                    "session_id": session_id,
                }),
            )
            .await?
            .to_string())
    }

    async fn prefetch(&self, query: &str, ctx: &ProviderCallContext) -> Result<String, BaseError> {
        let (user_id, scope_id, _) = self.identity(ctx)?;
        let payload = self
            .post(
                "/search",
                json!({"query": query, "user_id": user_id, "scope_id": scope_id}),
            )
            .await?;
        if let Some(text) = payload.get("context").and_then(Value::as_str) {
            return Ok(text.to_string());
        }
        let values = payload
            .get("results")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let lines: Vec<String> = values
            .into_iter()
            .filter_map(|item| {
                item.get("memory")
                    .and_then(Value::as_str)
                    .map(|text| format!("- {text}"))
            })
            .collect();
        Ok(if lines.is_empty() {
            String::new()
        } else {
            format!("## External Memory\n{}", lines.join("\n"))
        })
    }

    async fn sync_turn(
        &self,
        user_msg: &str,
        assistant_msg: &str,
        ctx: &ProviderCallContext,
    ) -> Result<(), BaseError> {
        let (user_id, scope_id, session_id) = self.identity(ctx)?;
        let _ = self
            .post(
                "/sync",
                json!({
                    "user_msg": user_msg,
                    "assistant_msg": assistant_msg,
                    "user_id": user_id,
                    "scope_id": scope_id,
                    "session_id": session_id,
                }),
            )
            .await?;
        Ok(())
    }

    fn system_prompt_block(&self) -> SystemPromptBlock {
        SystemPromptBlock::Text(
            "# External Memory\nUse the registered memory tools when durable facts are needed."
                .into(),
        )
    }
}
