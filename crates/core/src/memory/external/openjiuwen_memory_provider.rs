//! The port of
//! `openjiuwen/core/memory/external/openjiuwen_memory_provider.py` (370 lines) —
//! a [`MemoryProvider`] that drives **this crate's own** long-term engine.
//!
//! It is the "self" provider of the external layer: instead of calling an
//! out-of-process memory service, it builds a [`LongTermMemory`] over the store
//! handles it is given and exposes the engine's two recall paths as tools
//! (`ltm_search`, `ltm_search_summary`), plus a turn hook
//! ([`prefetch`](OpenJiuwenMemoryProvider::prefetch) /
//! [`sync_turn`](OpenJiuwenMemoryProvider::sync_turn)).
//!
//! # Divergences (documented)
//!
//! 1. **No store factories, no `config` dict.** Upstream's `self._config` plus
//!    its four `_create_*` methods build KV / vector / DB / embedding backends
//!    from a config mapping. The port injects every store (D6 / §3.2, the
//!    injected faces), so all five disappear. Two consequences: the constructor
//!    takes typed handles instead of `config`, and
//!    [`is_available`](OpenJiuwenMemoryProvider::is_available) answers "are the
//!    three handles present?" — upstream's second branch, "config names an
//!    embedding model", is unreachable without the factory that would consume
//!    it.
//! 2. **`vector_store` is spelled `memory_index`.** The engine dropped
//!    `vector_store` in favour of the injected [`BaseMemoryIndex`] (long_term
//!    divergence 3), so the handle the provider registers is a `BaseMemoryIndex`.
//! 3. **`engine_config` is dropped.** Upstream accepts a `MemoryEngineConfig`
//!    and never reads it (only `self._engine_config = engine_config`). The
//!    engine sets its own default config inside `register_store`.
//! 4. **`scope_config` is a typed parameter**, not `config["scope_config"]`
//!    parsed by `_parse_scope_config`.
//! 5. **The engine is not a singleton.** Upstream's `LongTermMemory()` returns
//!    the process-wide instance, which is why `initialize` guards
//!    `if self._ltm.kv_store is None` before registering. Under D6 the provider
//!    builds its own engine each time it initialises, so the guard would be
//!    vacuously true and is dropped — the provider always registers.
//! 6. **No exceptions.** The three `except Exception` handlers become `Result`
//!    arms: `handle_tool_call` and `prefetch` encode the failure the way
//!    upstream does (a JSON `{"error": …}` / a `warning` log), while
//!    `initialize` propagates a registration failure instead of raising
//!    uncaught.
//! 7. [`handle_tool_call`](OpenJiuwenMemoryProvider::handle_tool_call) reads
//!    `num` / `threshold` with `as_i64` / `as_f64`; upstream's
//!    `args.get("num", 5)` would pass a JSON `null` straight through.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use crate::common::exception::BaseError;
use crate::memory::long_term::config::MemoryScopeConfig;
use crate::memory::long_term::LongTermMemory;
use crate::memory::long_term_memory_contract::{
    AddMessagesRequest, AgentMemoryConfig, MemResult, MemorySearchRequest,
    LONG_TERM_MEMORY_DEFAULT_VALUE,
};
use crate::models::message::BaseMessage;
use crate::store::db::BaseDbStore;
use crate::store::embedding::Embedding;
use crate::store::index::BaseMemoryIndex;
use crate::store::kv::BaseKVStore;

use super::provider::{MemoryProvider, ProviderCallContext, SystemPromptBlock};

/// `DEFAULT_RECALL_USER_MEM_NUM` (`:26`).
pub const DEFAULT_RECALL_USER_MEM_NUM: i64 = 5;

/// `DEFAULT_RECALL_HISTORY_MEM_NUM` (`:27`).
pub const DEFAULT_RECALL_HISTORY_MEM_NUM: i64 = 3;

/// The `threshold` the provider pins on every recall (`:139`, `:154`).
pub const RECALL_THRESHOLD: f64 = 0.3;

/// `_SYSTEM_PROMPT_BLOCK` (`:29-57`) — the localized guidance block.
pub fn system_prompt_block() -> SystemPromptBlock {
    SystemPromptBlock::localized([
        (
            "cn",
            r#"# 长期记忆规则

## 自动写入记忆

系统具备跨会话长期记忆能力，并可能自动从对话中提取有长期价值的信息，包括：
- 用户画像：身份、偏好和习惯。
- 情景记忆：具体事件和决策。
- 语义记忆：背景知识和技术细节。
- 会话摘要：关键结论和主要讨论内容。

## 自动查询记忆

- 需要回忆用户信息、历史事件或背景知识时，调用 `ltm_search`。
- 需要回忆历史会话的主题或结论时，调用 `ltm_search_summary`。
- 查询应包含姓名、日期、事件或主题等关键字；结果不足时调整关键字后再搜索。
- 当前用户消息和当前任务上下文优先于历史记忆。
"#,
        ),
        (
            "en",
            r#"# Long-Term Memory Rules

## Automatic Memory Storage

The system provides cross-session long-term memory and may automatically extract information with lasting value from conversations, including:
- User profile: identity, preferences, and habits.
- Episodic memory: specific events and decisions.
- Semantic memory: background knowledge and technical details.
- Conversation summaries: key conclusions and main discussion points.

## Automatic Memory Retrieval

- When recalling user information, historical events, or background knowledge, call `ltm_search`.
- When recalling the topics or conclusions of previous conversations, call `ltm_search_summary`.
- Include keywords such as names, dates, events, or topics in queries; if results are insufficient, adjust the keywords and search again.
- The current user message and current task context take priority over historical memory.
"#,
        ),
    ])
}

/// `LTM_SEARCH_SCHEMA` (`:63`).
pub fn ltm_search_schema() -> Value {
    json!({
        "name": "ltm_search",
        "description": "在长期记忆中搜索相关信息。搜索范围包括用户用户画像、情景记忆和语义记忆。",
        "parameters": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "搜索查询内容"},
                "num": {
                    "type": "integer",
                    "description": "最大返回结果数量",
                    "default": DEFAULT_RECALL_USER_MEM_NUM,
                },
                "threshold": {
                    "type": "number",
                    "description": "最小相关性阈值 (0-1)",
                    "default": 0.3,
                },
            },
            "required": ["query"],
        },
    })
}

/// `LTM_SEARCH_SUMMARY_SCHEMA` (`:78`).
pub fn ltm_search_summary_schema() -> Value {
    json!({
        "name": "ltm_search_summary",
        "description": "在长期记忆中搜索历史会话摘要。用于回忆之前讨论的话题和达成的结论。",
        "parameters": {
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "搜索查询内容"},
                "num": {
                    "type": "integer",
                    "description": "最大返回结果数量",
                    "default": DEFAULT_RECALL_HISTORY_MEM_NUM,
                },
            },
            "required": ["query"],
        },
    })
}

/// `OpenJiuwenMemoryProvider` (`:105`) — the self-provider over the crate's
/// engine.
pub struct OpenJiuwenMemoryProvider {
    /// `self._ltm` — built by `initialize` (divergence 5), `None` before that.
    engine: Mutex<Option<Arc<LongTermMemory>>>,
    /// `self._kv_store`.
    kv_store: Option<Arc<dyn BaseKVStore>>,
    /// `self._vector_store` — a [`BaseMemoryIndex`] (divergence 2).
    memory_index: Option<Arc<dyn BaseMemoryIndex>>,
    /// `self._db_store`.
    db_store: Option<Arc<dyn BaseDbStore>>,
    /// `self._embedding_model`.
    embedding_model: Option<Arc<dyn Embedding>>,
    /// `self._scope_config` (divergence 4).
    scope_config: Option<MemoryScopeConfig>,
    /// `self._agent_memory_config`.
    agent_memory_config: AgentMemoryConfig,
    /// `self._is_initialized`.
    is_initialized: AtomicBool,
    /// `self._user_id` / `_scope_id` / `_session_id`.
    ids: Mutex<ProviderIds>,
}

/// The three ids the provider remembers between calls (`:136-138`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProviderIds {
    user_id: String,
    scope_id: String,
    session_id: String,
}

impl Default for ProviderIds {
    fn default() -> Self {
        Self {
            user_id: LONG_TERM_MEMORY_DEFAULT_VALUE.to_string(),
            scope_id: LONG_TERM_MEMORY_DEFAULT_VALUE.to_string(),
            session_id: LONG_TERM_MEMORY_DEFAULT_VALUE.to_string(),
        }
    }
}

impl OpenJiuwenMemoryProvider {
    /// `__init__` (`:114`) — every handle is optional; the stores the caller
    /// injects are the ones `initialize` registers.
    pub fn new(
        kv_store: Option<Arc<dyn BaseKVStore>>,
        memory_index: Option<Arc<dyn BaseMemoryIndex>>,
        db_store: Option<Arc<dyn BaseDbStore>>,
        embedding_model: Option<Arc<dyn Embedding>>,
        scope_config: Option<MemoryScopeConfig>,
        agent_memory_config: Option<AgentMemoryConfig>,
    ) -> Self {
        Self {
            engine: Mutex::new(None),
            kv_store,
            memory_index,
            db_store,
            embedding_model,
            scope_config,
            agent_memory_config: agent_memory_config.unwrap_or_default(),
            is_initialized: AtomicBool::new(false),
            ids: Mutex::new(ProviderIds::default()),
        }
    }

    /// An engine-only provider — nothing injected, so `is_available` is
    /// `false` and `initialize` logs and gives up.
    pub fn empty() -> Self {
        Self::new(None, None, None, None, None, None)
    }

    /// The engine once `initialize` has built one.
    fn engine(&self) -> Option<Arc<LongTermMemory>> {
        self.engine.lock().expect("engine lock").clone()
    }

    /// `kwargs.get(key, self._<key>)` (`:127-129`) — the override, else the
    /// remembered id.
    fn resolve(
        ids: &ProviderIds,
        user_id: Option<&String>,
        scope_id: Option<&String>,
        session_id: Option<&String>,
    ) -> (String, String, String) {
        (
            user_id.cloned().unwrap_or_else(|| ids.user_id.clone()),
            scope_id.cloned().unwrap_or_else(|| ids.scope_id.clone()),
            session_id
                .cloned()
                .unwrap_or_else(|| ids.session_id.clone()),
        )
    }

    /// `_handle_search` (`:347`).
    async fn handle_search(
        &self,
        engine: &LongTermMemory,
        args: &Map<String, Value>,
    ) -> Result<String, BaseError> {
        let ids = self.ids.lock().expect("ids lock").clone();
        let query = args.get("query").and_then(Value::as_str).unwrap_or("");
        let num = args
            .get("num")
            .and_then(Value::as_i64)
            .unwrap_or(DEFAULT_RECALL_USER_MEM_NUM);
        let threshold = args
            .get("threshold")
            .and_then(Value::as_f64)
            .unwrap_or(RECALL_THRESHOLD);

        let results = engine
            .search_user_mem(recall_request(
                query,
                num,
                &ids.user_id,
                &ids.scope_id,
                threshold,
            ))
            .await?;

        let entries: Vec<Value> = results.iter().map(search_entry).collect();
        Ok(results_document(&entries))
    }

    /// `_handle_search_summary` (`:364`).
    async fn handle_search_summary(
        &self,
        engine: &LongTermMemory,
        args: &Map<String, Value>,
    ) -> Result<String, BaseError> {
        let ids = self.ids.lock().expect("ids lock").clone();
        let query = args.get("query").and_then(Value::as_str).unwrap_or("");
        let num = args
            .get("num")
            .and_then(Value::as_i64)
            .unwrap_or(DEFAULT_RECALL_HISTORY_MEM_NUM);

        let results = engine
            .search_user_history_summary(recall_request(
                query,
                num,
                &ids.user_id,
                &ids.scope_id,
                RECALL_THRESHOLD,
            ))
            .await?;

        let entries: Vec<Value> = results.iter().map(summary_entry).collect();
        Ok(results_document(&entries))
    }
}

/// The search request the provider builds (`:348-355`, `:365-371`) — one
/// shape for all four recall call sites.
fn recall_request<'a>(
    query: &'a str,
    num: i64,
    user_id: &'a str,
    scope_id: &'a str,
    threshold: f64,
) -> MemorySearchRequest<'a> {
    MemorySearchRequest {
        query,
        num,
        user_id,
        scope_id,
        threshold,
    }
}

/// One `ltm_search` hit (`:352-360`).
fn search_entry(result: &MemResult) -> Value {
    json!({
        "id": result.mem_info.as_ref().map(|i| i.mem_id.as_str()).unwrap_or(""),
        "content": result.mem_info.as_ref().map(|i| i.content.as_str()).unwrap_or(""),
        "type": result.mem_info.as_ref().map(|i| i.type_.as_str()).unwrap_or("unknown"),
        "score": result.score,
    })
}

/// One `ltm_search_summary` hit (`:368-375`) — no `type` field.
fn summary_entry(result: &MemResult) -> Value {
    json!({
        "id": result.mem_info.as_ref().map(|i| i.mem_id.as_str()).unwrap_or(""),
        "content": result.mem_info.as_ref().map(|i| i.content.as_str()).unwrap_or(""),
        "score": result.score,
    })
}

/// `json.dumps({"results": …, "count": len(…)}, ensure_ascii=False)`.
fn results_document(entries: &[Value]) -> String {
    json!({"results": entries, "count": entries.len()}).to_string()
}

/// The batch `sync_turn` writes (`:235-240`) — a `user` message, then an
/// `assistant` one, each only when its text is non-empty.
fn turn_messages(user_msg: &str, assistant_msg: &str) -> Vec<BaseMessage> {
    let mut messages: Vec<BaseMessage> = Vec::new();
    if !user_msg.is_empty() {
        messages.push(text_message("user", user_msg));
    }
    if !assistant_msg.is_empty() {
        messages.push(text_message("assistant", assistant_msg));
    }
    messages
}

#[async_trait]
impl MemoryProvider for OpenJiuwenMemoryProvider {
    /// `name` (`:141`).
    fn name(&self) -> &str {
        "openjiuwen"
    }

    /// `is_available` (`:144`) — divergence 1.
    fn is_available(&self) -> bool {
        self.kv_store.is_some() && self.memory_index.is_some() && self.db_store.is_some()
    }

    /// `is_initialized` (property, `:150`).
    fn is_initialized(&self) -> bool {
        self.is_initialized.load(Ordering::SeqCst)
    }

    /// `initialize` (`:154`).
    async fn initialize(&self, ctx: &ProviderCallContext) -> Result<(), BaseError> {
        {
            let mut ids = self.ids.lock().expect("ids lock");
            if let Some(user_id) = &ctx.user_id {
                ids.user_id = user_id.clone();
            }
            if let Some(scope_id) = &ctx.scope_id {
                ids.scope_id = scope_id.clone();
            }
            if let Some(session_id) = &ctx.session_id {
                ids.session_id = session_id.clone();
            }
        }

        // `if not self._kv_store or not self._vector_store or not
        // self._db_store: logger.error(...); return` (`:165-167`) — the
        // factories that would fill the gaps are gone (divergence 1).
        let (Some(kv_store), Some(memory_index), Some(db_store)) = (
            self.kv_store.clone(),
            self.memory_index.clone(),
            self.db_store.clone(),
        ) else {
            log::error!("[OpenJiuwenMemoryProvider] Store creation failed");
            return Ok(());
        };

        // `self._ltm = LongTermMemory()` then the `kv_store is None` guard
        // (`:169-177`) — under D6 the engine is always fresh (divergence 5).
        let mut engine = LongTermMemory::new();
        engine.set_memory_index(memory_index);
        engine
            .register_store(kv_store, Some(db_store), self.embedding_model.clone(), None)
            .await?;

        if let Some(scope_config) = &self.scope_config {
            let scope_id = self.ids.lock().expect("ids lock").scope_id.clone();
            engine.set_scope_config(&scope_id, scope_config).await?;
        }

        *self.engine.lock().expect("engine lock") = Some(Arc::new(engine));
        self.is_initialized.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// `system_prompt_block` (`:180`).
    fn system_prompt_block(&self) -> SystemPromptBlock {
        system_prompt_block()
    }

    /// `get_tool_schemas` (`:183`).
    fn get_tool_schemas(&self) -> Vec<Value> {
        vec![ltm_search_schema(), ltm_search_summary_schema()]
    }

    /// `handle_tool_call` (`:186`).
    async fn handle_tool_call(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
    ) -> Result<String, BaseError> {
        let Some(engine) = self.engine() else {
            return Ok(json!({"error": "Memory provider not initialized"}).to_string());
        };
        if !self.is_initialized() {
            return Ok(json!({"error": "Memory provider not initialized"}).to_string());
        }

        let outcome = match tool_name {
            "ltm_search" => self.handle_search(&engine, args).await,
            "ltm_search_summary" => self.handle_search_summary(&engine, args).await,
            other => Ok(json!({"error": format!("Unknown tool: {other}")}).to_string()),
        };
        // `except Exception as e: return json.dumps({"error": str(e),
        // "results": []})` (`:195-196`).
        Ok(outcome
            .unwrap_or_else(|error| json!({"error": error.message(), "results": []}).to_string()))
    }

    /// `prefetch` (`:198`).
    async fn prefetch(&self, query: &str, ctx: &ProviderCallContext) -> Result<String, BaseError> {
        let Some(engine) = self.engine() else {
            return Ok(String::new());
        };
        if !self.is_initialized() {
            return Ok(String::new());
        }
        let ids = self.ids.lock().expect("ids lock").clone();
        let (user_id, scope_id, _) = Self::resolve(
            &ids,
            ctx.user_id.as_ref(),
            ctx.scope_id.as_ref(),
            ctx.session_id.as_ref(),
        );

        let mut parts: Vec<String> = Vec::new();
        match engine
            .search_user_mem(recall_request(
                query,
                DEFAULT_RECALL_USER_MEM_NUM,
                &user_id,
                &scope_id,
                RECALL_THRESHOLD,
            ))
            .await
        {
            Ok(results) if !results.is_empty() => {
                parts.push("## Related Memories".to_string());
                for result in results {
                    let info = result.mem_info.unwrap_or_default();
                    parts.push(format!(
                        "- [{}] {} (score: {:.2})",
                        info.type_.as_str(),
                        info.content,
                        result.score
                    ));
                }
            }
            Ok(_) => {}
            Err(error) => log::warn!("prefetch search_user_mem failed: {error}"),
        }

        match engine
            .search_user_history_summary(recall_request(
                query,
                DEFAULT_RECALL_HISTORY_MEM_NUM,
                &user_id,
                &scope_id,
                RECALL_THRESHOLD,
            ))
            .await
        {
            Ok(results) if !results.is_empty() => {
                parts.push("\n## Related History Summaries".to_string());
                for result in results {
                    let info = result.mem_info.unwrap_or_default();
                    parts.push(format!("- {} (score: {:.2})", info.content, result.score));
                }
            }
            Ok(_) => {}
            Err(error) => log::warn!("prefetch search_user_history_summary failed: {error}"),
        }

        Ok(if parts.is_empty() {
            String::new()
        } else {
            parts.join("\n")
        })
    }

    /// `sync_turn` (`:229`).
    async fn sync_turn(
        &self,
        user_msg: &str,
        assistant_msg: &str,
        ctx: &ProviderCallContext,
    ) -> Result<(), BaseError> {
        let Some(engine) = self.engine() else {
            return Ok(());
        };
        if !self.is_initialized() {
            return Ok(());
        }
        let ids = self.ids.lock().expect("ids lock").clone();
        let (user_id, scope_id, session_id) = Self::resolve(
            &ids,
            ctx.user_id.as_ref(),
            ctx.scope_id.as_ref(),
            ctx.session_id.as_ref(),
        );

        let messages = turn_messages(user_msg, assistant_msg);
        if messages.is_empty() {
            return Ok(());
        }

        // `except Exception as e: logger.warning(...)` (`:252-253`).
        if let Err(error) = engine
            .add_messages_full(AddMessagesRequest {
                messages: &messages,
                agent_config: &self.agent_memory_config,
                user_id: &user_id,
                scope_id: &scope_id,
                session_id: &session_id,
                timestamp: None,
                gen_mem: true,
                gen_mem_with_history_msg_num: 2,
            })
            .await
        {
            log::warn!("sync_turn add_messages failed: {error}");
        }
        Ok(())
    }

    /// `shutdown` (`:255`).
    async fn shutdown(&self) -> Result<(), BaseError> {
        self.is_initialized.store(false, Ordering::SeqCst);
        Ok(())
    }
}

/// A plain role + text [`BaseMessage`] (the crate has no `From<UserMessage>`).
fn text_message(role: &str, content: &str) -> BaseMessage {
    BaseMessage {
        role: role.to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use super::*;
    use crate::memory::long_term_memory_contract::{MemInfo, MemoryType};
    use crate::store::kv::sqlite::SqliteKVStore;
    use crate::store::testing::{DeterministicEmbedding, InMemoryMemoryIndex, SqliteDbStore};

    /// An in-memory KV store, index and database — the three handles
    /// `is_available` looks for.
    fn stores() -> (
        Arc<dyn BaseKVStore>,
        Arc<dyn BaseMemoryIndex>,
        Arc<dyn BaseDbStore>,
    ) {
        (
            Arc::new(SqliteKVStore::new(":memory:").expect("in-memory sqlite kv")),
            Arc::new(InMemoryMemoryIndex::new()),
            Arc::new(SqliteDbStore::new()),
        )
    }

    /// Upstream's `provider_with_stores` fixture (`test_…:67`).
    fn provider_with_stores() -> OpenJiuwenMemoryProvider {
        let (kv, index, db) = stores();
        OpenJiuwenMemoryProvider::new(
            Some(kv),
            Some(index),
            Some(db),
            Some(Arc::new(DeterministicEmbedding::new(8))),
            None,
            None,
        )
    }

    fn args(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect()
    }

    fn hit(mem_id: &str, content: &str, type_: MemoryType, score: f64) -> MemResult {
        MemResult {
            mem_info: Some(MemInfo {
                mem_id: mem_id.to_string(),
                content: content.to_string(),
                type_,
                timestamp: None,
            }),
            score,
        }
    }

    // ---- name & availability ----

    #[test]
    fn the_name_is_openjiuwen() {
        assert_eq!(provider_with_stores().name(), "openjiuwen");
    }

    #[test]
    fn availability_needs_all_three_injected_stores() {
        let (kv, index, db) = stores();
        assert!(OpenJiuwenMemoryProvider::new(
            Some(Arc::clone(&kv)),
            Some(Arc::clone(&index)),
            Some(Arc::clone(&db)),
            None,
            None,
            None,
        )
        .is_available());

        // Missing the database: not available (`:144`, `test_…:97`).
        assert!(
            !OpenJiuwenMemoryProvider::new(Some(kv), Some(index), None, None, None, None)
                .is_available()
        );
        assert!(!OpenJiuwenMemoryProvider::empty().is_available());
    }

    #[test]
    fn availability_ignores_the_embedding_handle() {
        // Upstream's probe never looks at `_embedding_model` (`:144`).
        let (kv, index, db) = stores();
        assert!(
            OpenJiuwenMemoryProvider::new(Some(kv), Some(index), Some(db), None, None, None)
                .is_available()
        );
    }

    // ---- initialize / shutdown ----

    #[test]
    fn the_provider_starts_uninitialized() {
        let provider = provider_with_stores();
        assert!(!provider.is_initialized());
        assert!(provider.engine().is_none());
    }

    #[tokio::test]
    async fn initialize_registers_the_stores_and_remembers_the_ids() {
        let provider = provider_with_stores();
        provider
            .initialize(
                &ProviderCallContext::new()
                    .with_user_id("u1")
                    .with_scope_id("scope1")
                    .with_session_id("sess1"),
            )
            .await
            .expect("initialize");

        assert!(provider.is_initialized());
        assert!(provider.engine().is_some());
        let ids = provider.ids.lock().expect("ids lock").clone();
        assert_eq!(ids.user_id, "u1");
        assert_eq!(ids.scope_id, "scope1");
        assert_eq!(ids.session_id, "sess1");
    }

    #[tokio::test]
    async fn initialize_without_the_ids_keeps_the_defaults() {
        let provider = provider_with_stores();
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");
        let ids = provider.ids.lock().expect("ids lock").clone();
        assert_eq!(ids.user_id, LONG_TERM_MEMORY_DEFAULT_VALUE);
        assert_eq!(ids.scope_id, LONG_TERM_MEMORY_DEFAULT_VALUE);
        assert_eq!(ids.session_id, LONG_TERM_MEMORY_DEFAULT_VALUE);
    }

    #[tokio::test]
    async fn initialize_without_stores_stays_uninitialized() {
        // `test_initialize_fails_if_store_creation_returns_none` (`test_…:216`):
        // the port has no factories, so a provider with no handles is the same
        // shape — logged, and `is_initialized` stays false.
        let provider = OpenJiuwenMemoryProvider::empty();
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");
        assert!(!provider.is_initialized());
        assert!(provider.engine().is_none());
    }

    #[tokio::test]
    async fn initialize_registers_the_scope_config() {
        // `test_initialize_sets_scope_config_when_non_default` (`test_…:159`).
        let (kv, index, db) = stores();
        let provider = OpenJiuwenMemoryProvider::new(
            Some(kv),
            Some(index),
            Some(db),
            None,
            Some(MemoryScopeConfig::default()),
            None,
        );
        provider
            .initialize(&ProviderCallContext::new().with_scope_id("scope1"))
            .await
            .expect("initialize");

        let engine = provider.engine().expect("engine");
        assert!(engine
            .get_scope_config("scope1")
            .await
            .expect("get scope config")
            .is_some());
    }

    #[tokio::test]
    async fn shutdown_clears_the_initialized_flag() {
        let provider = provider_with_stores();
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");
        assert!(provider.is_initialized());
        provider.shutdown().await.expect("shutdown");
        assert!(!provider.is_initialized());
    }

    // ---- system prompt & tool schemas ----

    #[test]
    fn the_system_prompt_block_is_localized() {
        // `test_returns_localized_prompt` (`test_…:227`).
        let block = system_prompt_block();
        let SystemPromptBlock::Localized(table) = block else {
            panic!("expected a localized block");
        };
        assert!(table["cn"].contains("# 长期记忆规则"));
        assert!(table["en"].contains("# Long-Term Memory Rules"));
        assert!(table["cn"].contains("ltm_search"));
        assert!(table["en"].contains("ltm_search_summary"));
    }

    #[test]
    fn the_tool_schemas_are_the_two_recall_tools() {
        // `test_returns_two_schemas` (`test_…:236`).
        let schemas = provider_with_stores().get_tool_schemas();
        assert_eq!(schemas.len(), 2);
        let names: Vec<&str> = schemas
            .iter()
            .map(|s| s["name"].as_str().unwrap_or(""))
            .collect();
        assert!(names.contains(&"ltm_search"));
        assert!(names.contains(&"ltm_search_summary"));
    }

    #[test]
    fn the_search_schema_requires_only_a_query() {
        // `test_ltm_search_schema_structure` (`test_…:243`).
        let schema = ltm_search_schema();
        assert_eq!(schema["name"], "ltm_search");
        assert!(schema["parameters"]["properties"]["query"].is_object());
        assert_eq!(schema["parameters"]["required"], json!(["query"]));
        assert_eq!(
            schema["parameters"]["properties"]["num"]["default"],
            json!(DEFAULT_RECALL_USER_MEM_NUM)
        );
    }

    #[test]
    fn the_summary_schema_requires_only_a_query() {
        let schema = ltm_search_summary_schema();
        assert_eq!(schema["name"], "ltm_search_summary");
        assert!(schema["parameters"]["properties"]["query"].is_object());
        assert_eq!(schema["parameters"]["required"], json!(["query"]));
        assert_eq!(
            schema["parameters"]["properties"]["num"]["default"],
            json!(DEFAULT_RECALL_HISTORY_MEM_NUM)
        );
    }

    #[test]
    fn the_defaults_match_upstreams_constants() {
        assert_eq!(DEFAULT_RECALL_USER_MEM_NUM, 5);
        assert_eq!(DEFAULT_RECALL_HISTORY_MEM_NUM, 3);
        assert_eq!(RECALL_THRESHOLD, 0.3);
    }

    // ---- handle_tool_call ----

    #[tokio::test]
    async fn handle_tool_call_before_initialize_is_an_error() {
        // `test_not_initialized_returns_error` (`test_…:256`).
        let provider = OpenJiuwenMemoryProvider::empty();
        let result = provider
            .handle_tool_call("ltm_search", &args(&[("query", json!("test"))]))
            .await
            .expect("handle");
        assert!(result.contains("Memory provider not initialized"));
    }

    #[tokio::test]
    async fn an_unknown_tool_is_an_error_naming_it() {
        // `test_unknown_tool_returns_error` (`test_…:263`).
        let provider = provider_with_stores();
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");
        let result = provider
            .handle_tool_call("unknown_tool", &Map::new())
            .await
            .expect("handle");
        assert!(result.contains("Unknown tool: unknown_tool"));
    }

    #[tokio::test]
    async fn an_empty_engine_answers_no_hits() {
        // `test_ltm_search_empty_results` (`test_…:301`).
        let provider = provider_with_stores();
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");
        let result = provider
            .handle_tool_call("ltm_search", &args(&[("query", json!("nothing"))]))
            .await
            .expect("handle");
        let parsed: Value = serde_json::from_str(&result).expect("json");
        assert_eq!(parsed["count"], json!(0));
        assert_eq!(parsed["results"], json!([]));

        let result = provider
            .handle_tool_call("ltm_search_summary", &args(&[("query", json!("nothing"))]))
            .await
            .expect("handle");
        let parsed: Value = serde_json::from_str(&result).expect("json");
        assert_eq!(parsed["count"], json!(0));
    }

    #[tokio::test]
    async fn a_recall_failure_is_encoded_in_the_json() {
        // `test_handle_tool_call_exception_returns_error` (`test_…:312`): a
        // blank scope id makes the engine refuse the search the way a broken
        // engine would.
        let provider = provider_with_stores();
        provider
            .initialize(&ProviderCallContext::new().with_scope_id(""))
            .await
            .expect("initialize");
        let result = provider
            .handle_tool_call("ltm_search", &args(&[("query", json!("test"))]))
            .await
            .expect("handle");
        let parsed: Value = serde_json::from_str(&result).expect("json");
        assert!(parsed["error"].is_string());
        assert_eq!(parsed["results"], json!([]));
    }

    // ---- the result mapping (upstream tests it through a mocked engine) ----

    #[test]
    fn a_search_entry_carries_id_content_type_and_score() {
        // `test_ltm_search_returns_results` (`test_…:272`).
        let entry = search_entry(&hit("m1", "likes Python", MemoryType::UserProfile, 0.92));
        assert_eq!(entry["id"], json!("m1"));
        assert_eq!(entry["content"], json!("likes Python"));
        assert_eq!(entry["type"], json!("user_profile"));
        assert_eq!(entry["score"], json!(0.92));
    }

    #[test]
    fn a_summary_entry_has_no_type_field() {
        // `test_ltm_search_summary_returns_results` (`test_…:288`).
        let entry = summary_entry(&hit(
            "s1",
            "discussed Rust vs Java",
            MemoryType::Summary,
            0.78,
        ));
        assert_eq!(entry["id"], json!("s1"));
        assert_eq!(entry["content"], json!("discussed Rust vs Java"));
        assert_eq!(entry["score"], json!(0.78));
        assert!(entry.get("type").is_none());
    }

    #[test]
    fn a_missing_mem_info_falls_back_to_empty_strings() {
        // The port's `mem_info` is `Option` (contract divergence); upstream's
        // non-Option annotation means this arm is unreachable there.
        let entry = search_entry(&MemResult {
            mem_info: None,
            score: 0.0,
        });
        assert_eq!(entry["id"], json!(""));
        assert_eq!(entry["content"], json!(""));
        assert_eq!(entry["type"], json!("unknown"));
    }

    #[test]
    fn the_recall_request_pins_the_threshold_it_is_given() {
        let request = recall_request(
            "q",
            DEFAULT_RECALL_USER_MEM_NUM,
            "u1",
            "s1",
            RECALL_THRESHOLD,
        );
        assert_eq!(request.query, "q");
        assert_eq!(request.num, 5);
        assert_eq!(request.user_id, "u1");
        assert_eq!(request.scope_id, "s1");
        assert_eq!(request.threshold, 0.3);
    }

    // ---- prefetch / sync_turn ----

    #[tokio::test]
    async fn prefetch_before_initialize_is_empty() {
        // `test_not_initialized_returns_empty` (`test_…:325`).
        let provider = OpenJiuwenMemoryProvider::empty();
        let text = provider
            .prefetch("test query", &ProviderCallContext::new())
            .await
            .expect("prefetch");
        assert_eq!(text, "");
    }

    #[tokio::test]
    async fn prefetch_with_no_hits_is_empty() {
        // `test_prefetch_no_results_returns_empty` (`test_…:376`).
        let provider = provider_with_stores();
        provider
            .initialize(&ProviderCallContext::new())
            .await
            .expect("initialize");
        let text = provider
            .prefetch("nothing", &ProviderCallContext::new())
            .await
            .expect("prefetch");
        assert_eq!(text, "");
    }

    #[tokio::test]
    async fn sync_turn_before_initialize_is_a_no_op() {
        // `test_not_initialized_does_nothing` (`test_…:413`).
        let provider = OpenJiuwenMemoryProvider::empty();
        provider
            .sync_turn("hello", "hi", &ProviderCallContext::new())
            .await
            .expect("sync turn");
    }

    #[test]
    fn a_turn_is_a_user_message_then_an_assistant_one() {
        // `test_sync_turn_with_both_messages` / `…only_user_msg` /
        // `…only_assistant_msg` / `…empty_messages` (`test_…:420-457`).
        let both = turn_messages("hello", "hi there");
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].role, "user");
        assert_eq!(both[0].content_str(), "hello");
        assert_eq!(both[1].role, "assistant");
        assert_eq!(both[1].content_str(), "hi there");

        let user_only = turn_messages("hello", "");
        assert_eq!(user_only.len(), 1);
        assert_eq!(user_only[0].role, "user");

        let assistant_only = turn_messages("", "hi there");
        assert_eq!(assistant_only.len(), 1);
        assert_eq!(assistant_only[0].role, "assistant");

        assert!(turn_messages("", "").is_empty());
    }
}
