//! Long-term memory for `ReActAgent`, implemented as a standalone rail.
//!
//! The rail owns request scope, recall, prompt injection and writes.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::task::{Poll, Waker};

use async_trait::async_trait;
use chrono::Utc;
use futures::FutureExt;
use serde_json::{Map, Value};
use tokio::task::{JoinError, JoinHandle};

use super::{AgentCallbackContext, AgentCallbackEvent, AgentRail};
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::memory::long_term::{LongTermMemory, VariableNames};
use crate::memory::long_term_memory_contract::{
    AddMessagesRequest, AgentMemoryConfig, MemorySearchRequest,
};
use crate::models::BaseMessage;

static NEXT_RAIL_ID: AtomicU64 = AtomicU64::new(1);
const ATTACHMENT_KEY: &str = "openjiuwen_react_memory";

#[derive(Clone)]
pub struct ReActAgentMemoryRail {
    inner: Arc<MemoryRailInner>,
    scope_id: String,
    config: AgentMemoryConfig,
    vector_enabled: bool,
    state_key: String,
}

struct MemoryRailInner {
    engine: Arc<LongTermMemory>,
    writes: Mutex<MemoryWrites>,
    barrier: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct MemoryWrites {
    tasks: Vec<JoinHandle<Result<(), BaseError>>>,
    error: Option<BaseError>,
    waiter: Option<Waker>,
}

struct ReActMemoryInvocation {
    rail: ReActAgentMemoryRail,
    write_query: Option<String>,
    user_id: String,
    scope_id: String,
    conversation_id: String,
    config: AgentMemoryConfig,
    prompt: Option<String>,
    write_started: Mutex<bool>,
}

impl From<Arc<LongTermMemory>> for ReActAgentMemoryRail {
    fn from(engine: Arc<LongTermMemory>) -> Self {
        Self::new(engine)
    }
}

impl ReActAgentMemoryRail {
    pub fn new(engine: Arc<LongTermMemory>) -> Self {
        Self {
            inner: Arc::new(MemoryRailInner {
                engine,
                writes: Mutex::new(MemoryWrites::default()),
                barrier: tokio::sync::Mutex::new(()),
            }),
            scope_id: String::new(),
            config: AgentMemoryConfig::default(),
            vector_enabled: true,
            state_key: new_state_key(),
        }
    }

    pub fn with_config(mut self, scope_id: impl Into<String>, config: AgentMemoryConfig) -> Self {
        self.scope_id = scope_id.into();
        self.config = config;
        self.state_key = new_state_key();
        self
    }

    /// Declare whether this memory engine has a configured vector index.
    pub fn with_vector_enabled(mut self, vector_enabled: bool) -> Self {
        self.vector_enabled = vector_enabled;
        self
    }

    fn effective_config(&self) -> AgentMemoryConfig {
        let mut config = self.config.clone();
        if !self.vector_enabled {
            config.enable_long_term_mem = false;
            config.enable_user_profile = false;
            config.enable_semantic_memory = false;
            config.enable_episodic_memory = false;
            config.enable_summary_memory = false;
        }
        config
    }

    pub fn engine(&self) -> &Arc<LongTermMemory> {
        &self.inner.engine
    }

    pub async fn wait_for_memory(&self) -> Result<(), BaseError> {
        let _barrier = self.inner.barrier.lock().await;
        futures::future::poll_fn(|cx| {
            let mut writes = self.inner.writes.lock().expect("memory writes lock");
            writes.waiter = Some(cx.waker().clone());
            let mut index = 0;
            while index < writes.tasks.len() {
                match Pin::new(&mut writes.tasks[index]).poll(cx) {
                    Poll::Pending => index += 1,
                    Poll::Ready(result) => {
                        drop(writes.tasks.swap_remove(index));
                        writes.record(result);
                    }
                }
            }
            if writes.tasks.is_empty() {
                writes.waiter = None;
                Poll::Ready(writes.error.take().map_or(Ok(()), Err))
            } else {
                Poll::Pending
            }
        })
        .await
    }

    pub async fn drain(&self) -> Result<(), BaseError> {
        self.wait_for_memory().await
    }

    fn reap_finished_writes(&self) {
        let Ok(_barrier) = self.inner.barrier.try_lock() else {
            return;
        };
        let mut writes = self.inner.writes.lock().expect("memory writes lock");
        let mut index = 0;
        while index < writes.tasks.len() {
            if !writes.tasks[index].is_finished() {
                index += 1;
                continue;
            }
            if let Some(result) = (&mut writes.tasks[index]).now_or_never() {
                drop(writes.tasks.swap_remove(index));
                writes.record(result);
            } else {
                index += 1;
            }
        }
    }

    fn schedule_write(&self, invocation: &ReActMemoryInvocation, answer: Option<String>) {
        self.reap_finished_writes();
        let engine = self.engine().clone();
        let query = invocation.write_query.clone();
        let user_id = invocation.user_id.clone();
        let scope_id = invocation.scope_id.clone();
        let session_id = invocation.conversation_id.clone();
        let config = self.effective_config();
        let mut writes = self.inner.writes.lock().expect("memory writes lock");
        writes.tasks.push(tokio::spawn(async move {
            let result = write_messages(
                &engine,
                query.as_deref(),
                answer.as_deref(),
                &user_id,
                &scope_id,
                &session_id,
                &config,
            )
            .await;
            if let Err(error) = &result {
                log::error!("Add memory failed: {error}");
            }
            result
        }));
        let waiter = writes.waiter.take();
        drop(writes);
        if let Some(waiter) = waiter {
            waiter.wake();
        }
    }

    async fn recall(&self, ctx: &mut AgentCallbackContext<'_>) -> Result<(), BaseError> {
        if ctx
            .invocation
            .get::<ReActMemoryInvocation>(&self.state_key)
            .is_some()
        {
            return Ok(());
        }
        let query = ctx.invocation.query.clone().unwrap_or_default();
        let user_id = ctx
            .invocation
            .query_payload
            .as_ref()
            .and_then(|payload| payload.get("user_id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let conversation_id = ctx.invocation.conversation_id.clone().unwrap_or_default();
        let config = self.effective_config();
        let fields = recall(self.engine(), &query, &user_id, &self.scope_id, &config).await?;
        let invocation = Arc::new(ReActMemoryInvocation {
            rail: self.clone(),
            write_query: Some(query),
            user_id,
            scope_id: self.scope_id.clone(),
            conversation_id,
            config: self.config.clone(),
            prompt: memory_prompt(&fields),
            write_started: Mutex::new(false),
        });
        ctx.invocation.insert(self.state_key.clone(), invocation);
        Ok(())
    }

    fn inject_prompt(&self, ctx: &mut AgentCallbackContext<'_>) {
        let invocation = ctx.invocation.get::<ReActMemoryInvocation>(&self.state_key);
        let Some(messages) = ctx.inputs.get_mut("messages").and_then(Value::as_array_mut) else {
            return;
        };
        messages.retain(|message| {
            message
                .get("metadata")
                .and_then(|metadata| metadata.get(ATTACHMENT_KEY))
                .and_then(Value::as_str)
                != Some(self.scope_id.as_str())
        });
        let Some(prompt) = invocation.as_ref().and_then(|state| state.prompt.as_ref()) else {
            return;
        };
        let message = BaseMessage {
            role: "system".into(),
            content: Value::String(prompt.clone()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: Some(
                serde_json::json!({ ATTACHMENT_KEY: self.scope_id, "rail_transient": true }),
            ),
        };
        let insert_at = messages
            .iter()
            .position(|message| message.get("role").and_then(Value::as_str) != Some("system"))
            .unwrap_or(messages.len());
        messages.insert(
            insert_at,
            serde_json::to_value(message).expect("message serializes"),
        );
    }

    fn commit_result(&self, ctx: &AgentCallbackContext<'_>) {
        let Some(invocation) = ctx.invocation.get::<ReActMemoryInvocation>(&self.state_key) else {
            return;
        };
        let Some(result) = ctx.inputs.get("result") else {
            return;
        };
        if !enabled(&invocation.scope_id, &invocation.config) {
            return;
        }
        let Some(answer) = answer_text(result).filter(|text| !text.is_empty()) else {
            return;
        };
        let mut started = invocation
            .write_started
            .lock()
            .expect("memory invocation lock");
        if *started {
            return;
        }
        *started = true;
        drop(started);
        invocation
            .rail
            .schedule_write(&invocation, Some(answer.to_owned()));
    }
}

impl MemoryWrites {
    fn record(&mut self, result: Result<Result<(), BaseError>, JoinError>) {
        let result = result.unwrap_or_else(|error| {
            Err(build_error(
                StatusCode::AgentControllerExecutionCallFailed,
                format!("memory task failed: {error}"),
            ))
        });
        if self.error.is_none() {
            self.error = result.err();
        }
    }
}

#[async_trait]
impl AgentRail for ReActAgentMemoryRail {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        match event {
            AgentCallbackEvent::BeforeInvoke => self.recall(ctx).await?,
            AgentCallbackEvent::BeforeModelCall => self.inject_prompt(ctx),
            AgentCallbackEvent::InvokeCompleted => self.commit_result(ctx),
            _ => {}
        }
        Ok(())
    }
    async fn drain(&self) -> Result<(), BaseError> {
        self.wait_for_memory().await
    }
}

fn new_state_key() -> String {
    format!(
        "react-memory:{}",
        NEXT_RAIL_ID.fetch_add(1, Ordering::Relaxed)
    )
}

fn memory_prompt(fields: &Map<String, Value>) -> Option<String> {
    if fields.is_empty() {
        return None;
    }
    let mut lines = vec!["以下是与当前问题相关的长期记忆，请仅在相关时参考：".to_owned()];
    for (name, value) in fields {
        let text = value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string());
        lines.push(format!("{name}: {text}"));
    }
    Some(lines.join("\n"))
}

fn answer_text(result: &Value) -> Option<&str> {
    if let Some(text) = result.as_str() {
        return Some(text);
    }
    if result.get("result_type").and_then(Value::as_str) == Some("answer") {
        return result.get("output").and_then(Value::as_str);
    }
    if result.get("type").and_then(Value::as_str) == Some("answer") {
        return result.get("payload")?.get("output").and_then(Value::as_str);
    }
    None
}

fn enabled(scope_id: &str, config: &AgentMemoryConfig) -> bool {
    !scope_id.is_empty() && (config.enable_long_term_mem || !config.mem_variables.is_empty())
}

async fn recall(
    engine: &LongTermMemory,
    query: &str,
    user_id: &str,
    scope_id: &str,
    config: &AgentMemoryConfig,
) -> Result<Map<String, Value>, BaseError> {
    let mut keywords = Map::new();
    if !enabled(scope_id, config) || user_id.is_empty() {
        return Ok(keywords);
    }
    if !config.mem_variables.is_empty() {
        // Fail-open: a variable read failure (bad scope, storage error) must
        // not abort the turn. Degrade to no variables, like the semantic and
        // summary searches below.
        match engine
            .get_variables(VariableNames::All, user_id, scope_id)
            .await
        {
            Ok(variables) if !variables.is_empty() => {
                let filtered: BTreeMap<_, _> = variables
                    .into_iter()
                    .filter(|(name, _)| config.mem_variables.iter().any(|p| p.name == *name))
                    .collect();
                keywords.insert(
                    "sys_memory_variables".into(),
                    Value::String(serde_json::to_string(&filtered).expect("string map serializes")),
                );
            }
            Ok(_) => {}
            Err(error) => log::warn!(
                "[LongTermMemory] failed to load memory variables, continuing without them: \
                 {error}"
            ),
        }
    }
    if !config.enable_long_term_mem {
        return Ok(keywords);
    }
    let contents = match recall_contents(engine, query, user_id, scope_id, config).await {
        Ok(contents) => contents,
        Err(error) => {
            // Recall is best-effort: log and continue with no memory rather
            // than failing the turn.
            log::warn!("[LongTermMemory] failed to search mem, continuing without it: {error}");
            Vec::new()
        }
    };
    keywords.insert(
        "sys_long_term_memory".into(),
        Value::String(serde_json::to_string(&contents).expect("string vector serializes")),
    );
    Ok(keywords)
}

async fn recall_contents(
    engine: &LongTermMemory,
    query: &str,
    user_id: &str,
    scope_id: &str,
    config: &AgentMemoryConfig,
) -> Result<Vec<String>, BaseError> {
    let mut contents = Vec::new();
    if config.enable_user_profile || config.enable_semantic_memory || config.enable_episodic_memory
    {
        let fragments = engine
            .search_user_mem(MemorySearchRequest {
                query,
                num: 10,
                user_id,
                scope_id,
                threshold: 0.3,
            })
            .await?;
        if !fragments.is_empty() {
            contents.push("用户画像记忆：".into());
            contents.extend(
                fragments
                    .into_iter()
                    .filter_map(|hit| hit.mem_info.map(|info| info.content)),
            );
        }
    }
    if config.enable_summary_memory {
        let summaries = engine
            .search_user_history_summary(MemorySearchRequest {
                query,
                num: 5,
                user_id,
                scope_id,
                threshold: 0.3,
            })
            .await?;
        if !summaries.is_empty() {
            contents.push("摘要记忆：".into());
            contents.extend(
                summaries
                    .into_iter()
                    .filter_map(|hit| hit.mem_info.map(|info| info.content)),
            );
        }
    }
    Ok(contents)
}

async fn write_messages(
    engine: &LongTermMemory,
    query: Option<&str>,
    response: Option<&str>,
    user_id: &str,
    scope_id: &str,
    session_id: &str,
    config: &AgentMemoryConfig,
) -> Result<(), BaseError> {
    if scope_id.is_empty() || user_id.is_empty() {
        return Ok(());
    }
    let mut messages = Vec::with_capacity(2);
    if let Some(query) = query.filter(|text| !text.is_empty()) {
        messages.push(memory_message("user", query));
    }
    if let Some(response) = response.filter(|text| !text.is_empty()) {
        messages.push(memory_message("assistant", response));
    }
    engine
        .add_messages_full(AddMessagesRequest {
            messages: &messages,
            agent_config: config,
            user_id,
            scope_id,
            session_id,
            timestamp: Some(Utc::now()),
            gen_mem: true,
            gen_mem_with_history_msg_num: 2,
        })
        .await
        .map(|_| ())
}

fn memory_message(role: &str, content: &str) -> BaseMessage {
    BaseMessage {
        role: role.into(),
        content: Value::String(content.into()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::schema::Param;

    /// A configured variable makes `recall()` take the variable-read path.
    fn config_with_variable() -> AgentMemoryConfig {
        AgentMemoryConfig {
            mem_variables: vec![Param::string("称谓", "用户希望被如何称呼", false)],
            ..AgentMemoryConfig::default()
        }
    }

    fn invocation_context() -> AgentCallbackContext<'static> {
        let mut ctx = AgentCallbackContext::new();
        ctx.invocation.query = Some("你好".into());
        ctx.invocation.conversation_id = Some("conv-1".into());
        ctx.invocation.query_payload = Some(serde_json::json!({ "user_id": "user-1" }));
        ctx
    }

    #[tokio::test]
    async fn variable_recall_failure_does_not_abort_the_turn() {
        // An engine with no stores makes `get_variables` fail deterministically.
        let rail = ReActAgentMemoryRail::new(Arc::new(LongTermMemory::new()))
            .with_config("test-scope", config_with_variable());
        let mut ctx = invocation_context();

        rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut ctx)
            .await
            .expect("variable read failure must not fail the turn");

        // Recall still completed and recorded its per-invocation state.
        assert!(ctx
            .invocation
            .get::<ReActMemoryInvocation>(&rail.state_key)
            .is_some());
    }

    #[tokio::test]
    async fn semantic_recall_failure_does_not_abort_the_turn() {
        // No vector index behind the engine: long-term search fails, and the
        // turn must continue with an empty memory block.
        let rail = ReActAgentMemoryRail::new(Arc::new(LongTermMemory::new()))
            .with_config("test-scope", AgentMemoryConfig::default());
        let mut ctx = invocation_context();

        rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut ctx)
            .await
            .expect("semantic recall failure must not fail the turn");
        assert!(ctx
            .invocation
            .get::<ReActMemoryInvocation>(&rail.state_key)
            .is_some());
    }
}
