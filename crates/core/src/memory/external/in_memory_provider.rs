//! 进程内记忆后端，供示例和测试使用。进程重启后数据丢失。
//!
//! 检索是空白分词的文本匹配，没有向量检索或磁盘持久化。

use std::sync::RwLock;

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};

use super::provider::{MemoryProvider, ProviderCallContext, SystemPromptBlock};

const SEARCH_TOOL: &str = "external_memory_search";
const REMEMBER_TOOL: &str = "external_memory_remember";

#[derive(Debug, Clone)]
struct MemoryEntry {
    content: String,
    user_id: String,
    scope_id: String,
}

/// 与 HTTP、插件 provider 使用同一套 [`MemoryProvider`] 生命周期。
pub struct InMemoryMemoryProvider {
    entries: RwLock<Vec<MemoryEntry>>,
    identity: RwLock<(String, String, String)>,
}

impl Default for InMemoryMemoryProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryMemoryProvider {
    pub fn new() -> Self {
        Self {
            entries: RwLock::new(Vec::new()),
            identity: RwLock::new((
                "__default__".into(),
                "__default__".into(),
                "__default__".into(),
            )),
        }
    }

    pub fn remember(&self, content: impl Into<String>) {
        let (user_id, scope_id, _) = self.identity.read().expect("memory identity lock").clone();
        self.entries
            .write()
            .expect("memory entries lock")
            .push(MemoryEntry {
                content: content.into(),
                user_id,
                scope_id,
            });
    }

    fn matching(&self, query: &str) -> Vec<String> {
        let query_terms: Vec<String> = query
            .split_whitespace()
            .map(|term| term.to_ascii_lowercase())
            .filter(|term| !term.is_empty())
            .collect();
        let (user_id, scope_id, _) = self.identity.read().expect("memory identity lock").clone();
        let entries = self.entries.read().expect("memory entries lock");
        entries
            .iter()
            .filter(|entry| entry.user_id == user_id && entry.scope_id == scope_id)
            .filter(|entry| {
                query_terms.is_empty()
                    || query_terms
                        .iter()
                        .any(|term| entry.content.to_ascii_lowercase().contains(term))
            })
            .map(|entry| entry.content.clone())
            .take(8)
            .collect()
    }
}

#[async_trait]
impl MemoryProvider for InMemoryMemoryProvider {
    fn name(&self) -> &str {
        "in_memory"
    }

    fn is_available(&self) -> bool {
        true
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
        vec![
            json!({
                "name": SEARCH_TOOL,
                "description": "Search durable external memory for relevant facts and preferences.",
                "parameters": {
                    "type": "object",
                    "properties": {"query": {"type": "string"}},
                    "required": ["query"]
                }
            }),
            json!({
                "name": REMEMBER_TOOL,
                "description": "Store a durable fact or preference in external memory.",
                "parameters": {
                    "type": "object",
                    "properties": {"content": {"type": "string"}},
                    "required": ["content"]
                }
            }),
        ]
    }

    async fn handle_tool_call(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
    ) -> Result<String, BaseError> {
        match tool_name {
            SEARCH_TOOL => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                let results: Vec<Value> = self
                    .matching(query)
                    .into_iter()
                    .map(|content| json!({"memory": content, "score": 1.0}))
                    .collect();
                Ok(json!({"results": results, "count": results.len()}).to_string())
            }
            REMEMBER_TOOL => {
                let content = args
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if content.is_empty() {
                    return Ok(json!({"error": "content is required"}).to_string());
                }
                self.remember(content);
                Ok(json!({"result": "Fact stored."}).to_string())
            }
            other => Ok(json!({"error": format!("Unknown memory tool: {other}")}).to_string()),
        }
    }

    async fn prefetch(&self, query: &str, _ctx: &ProviderCallContext) -> Result<String, BaseError> {
        let matches = self.matching(query);
        if matches.is_empty() {
            return Ok(String::new());
        }
        Ok(format!(
            "## External Memory\n{}",
            matches
                .into_iter()
                .map(|item| format!("- {item}"))
                .collect::<Vec<_>>()
                .join("\n")
        ))
    }

    async fn sync_turn(
        &self,
        user_msg: &str,
        assistant_msg: &str,
        _ctx: &ProviderCallContext,
    ) -> Result<(), BaseError> {
        if !user_msg.trim().is_empty() {
            self.remember(user_msg.trim());
        }
        let _ = assistant_msg;
        Ok(())
    }

    fn system_prompt_block(&self) -> SystemPromptBlock {
        SystemPromptBlock::Text(
            "# External Memory\nUse external_memory_search for durable facts and external_memory_remember to store an explicit fact."
                .into(),
        )
    }
}
