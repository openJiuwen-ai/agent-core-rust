//! The shared long-term memory instance used by `LLMAgent` and `LLMController`.
//!
//! This adapter supplies named prompt-template keywords and writes only the
//! user's question and final answer. `LLMAgentMemoryRail` owns its lifecycle:
//! recall once before invocation and schedule writes after successful execution.
//! The owner supplies one `Arc<LongTermMemory>` to both agent and controller;
//! user, scope and session identities are supplied for each invocation.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::Utc;
use serde_json::{Map, Value};

use crate::common::exception::BaseError;
use crate::memory::long_term::{LongTermMemory, VariableNames};
use crate::memory::long_term_memory_contract::{
    AddMessagesRequest, AgentMemoryConfig, MemorySearchRequest,
};
use crate::models::message::BaseMessage;

/// The direct memory integration shared by an application agent and controller.
#[derive(Clone)]
pub struct LLMAgentMemory {
    engine: Arc<LongTermMemory>,
}

impl LLMAgentMemory {
    pub fn new(engine: Arc<LongTermMemory>) -> Self {
        Self { engine }
    }

    /// The exact engine shared with the controller, not a new memory instance.
    pub fn engine(&self) -> &Arc<LongTermMemory> {
        &self.engine
    }

    /// Python's `_enable_memory`: a scope and either long-term memory or variables.
    pub fn enabled(scope_id: &str, config: &AgentMemoryConfig) -> bool {
        !scope_id.is_empty() && (config.enable_long_term_mem || !config.mem_variables.is_empty())
    }

    /// Recall Python-compatible JSON strings for the two system prompt keywords.
    ///
    /// Variable errors propagate as in Python (the variable lookup is outside
    /// its `try` block). Fragment/summary search failures retain any variables
    /// and return `sys_long_term_memory = "[]"`.
    pub async fn recall(
        &self,
        query: &str,
        user_id: &str,
        scope_id: &str,
        config: &AgentMemoryConfig,
    ) -> Result<Map<String, Value>, BaseError> {
        let mut keywords = Map::new();
        if !Self::enabled(scope_id, config) || user_id.is_empty() {
            return Ok(keywords);
        }

        if !config.mem_variables.is_empty() {
            // Read all variables and then filter, matching the Python
            // controller's omission of the keyword when there are no variables.
            let variables = self
                .engine
                .get_variables(VariableNames::All, user_id, scope_id)
                .await?;
            if !variables.is_empty() {
                let filtered: BTreeMap<_, _> = variables
                    .into_iter()
                    .filter(|(name, _)| config.mem_variables.iter().any(|p| p.name == *name))
                    .collect();
                keywords.insert(
                    "sys_memory_variables".into(),
                    Value::String(serde_json::to_string(&filtered).expect("string map serializes")),
                );
            }
        }

        if !config.enable_long_term_mem {
            return Ok(keywords);
        }

        let contents = match self.recall_contents(query, user_id, scope_id, config).await {
            Ok(contents) => contents,
            Err(error) => {
                log::error!("[LongTermMemory] failed to search mem: {error}");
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
        &self,
        query: &str,
        user_id: &str,
        scope_id: &str,
        config: &AgentMemoryConfig,
    ) -> Result<Vec<String>, BaseError> {
        let mut contents = Vec::new();
        // These switches enable the fragment bucket collectively in Python.
        // They do not individually filter the memory types returned by search.
        if config.enable_user_profile
            || config.enable_semantic_memory
            || config.enable_episodic_memory
        {
            let fragments = self
                .engine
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
            let summaries = self
                .engine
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

    /// 写入非空的用户问题和回答到记忆引擎
    /// 如果用户问题或回答为空，则不写入到记忆引擎
    pub async fn write_messages(
        &self,
        query: Option<&str>,
        response: Option<&str>,
        user_id: &str,
        scope_id: &str,
        session_id: &str,
        config: &AgentMemoryConfig,
    ) -> Result<(), BaseError> {
        // 如果记忆引擎未启用或用户ID为空，则不写入到记忆引擎
        if !Self::enabled(scope_id, config) || user_id.is_empty() {
            return Ok(());
        }
        // 创建一个容量为2的消息列表
        let mut messages = Vec::with_capacity(2);
        // 如果用户问题不为空，则添加到消息列表
        if let Some(query) = query.filter(|text| !text.is_empty()) {
            messages.push(memory_message("user", query));
        }
        // 如果回答不为空，则添加到消息列表
        if let Some(response) = response.filter(|text| !text.is_empty()) {
            messages.push(memory_message("assistant", response));
        }

        // 将消息列表写入到记忆引擎
        self.engine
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
            .await?;
        Ok(())
    }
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

#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;
    use serde_json::json;

    use super::*;
    use crate::common::schema::Param;
    use crate::memory::long_term::RecentMessagesRequest;
    use crate::memory::long_term_memory_contract::MemoryType;
    use crate::memory::memory_events::{MemoryEvent, MemoryEventPayload, MemoryEventSink};
    use crate::models::client::BaseModelClient;
    use crate::models::model::Model;
    use crate::models::model_request_config::ModelClientConfig;
    use crate::models::{AssistantMessage, AssistantMessageChunk};
    use crate::store::index::{BaseMemoryIndex, MemoryDoc};
    use crate::store::kv::value::RedisValue;
    use crate::store::kv::{BaseKVStore, SqliteKVStore};
    use crate::store::testing::{
        DeterministicEmbedding, InMemoryMemoryIndex, InMemoryMessageStore,
    };
    use crate::tools::tool_info::ToolInfo;

    struct ScriptedModel {
        responses: Vec<&'static str>,
        calls: Mutex<usize>,
    }

    #[async_trait]
    impl BaseModelClient for ScriptedModel {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            let mut calls = self.calls.lock().unwrap();
            let response = self.responses[(*calls).min(self.responses.len() - 1)];
            *calls += 1;
            Ok(AssistantMessage::new(response))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> futures::stream::BoxStream<'static, Result<AssistantMessageChunk, BaseError>> {
            Box::pin(futures::stream::empty())
        }
    }

    #[derive(Default)]
    struct Events(Mutex<Vec<(MemoryEvent, MemoryEventPayload)>>);

    #[async_trait]
    impl MemoryEventSink for Events {
        async fn emit(&self, event: MemoryEvent, payload: MemoryEventPayload) {
            self.0.lock().unwrap().push((event, payload));
        }
    }

    struct Fixture {
        memory: LLMAgentMemory,
        kv: Arc<SqliteKVStore>,
        index: Arc<InMemoryMemoryIndex>,
        events: Arc<Events>,
    }

    async fn fixture() -> Fixture {
        let mut engine = LongTermMemory::new();
        let index = Arc::new(InMemoryMemoryIndex::new());
        index.set_embedding_model(Arc::new(DeterministicEmbedding::new(8)));
        engine.set_memory_index(index.clone());
        let kv = Arc::new(SqliteKVStore::new(":memory:").unwrap());
        engine
            .register_store(
                kv.clone(),
                None,
                Some(Arc::new(DeterministicEmbedding::new(8))),
                Some(Arc::new(InMemoryMessageStore::new())),
            )
            .await
            .unwrap();
        engine.set_base_llm(Model::with_client(
            Box::new(ScriptedModel {
                responses: vec![
                    r#"{"has_key_information":true,"variables":[{"variable_key":"姓名","variable_value":"小明"}],"summary":"小明 介绍自己的姓名"}"#,
                    r#"{"user_profile":[{"content":"小明 的姓名是小明"}]}"#,
                ],
                calls: Mutex::new(0),
            }),
            ModelClientConfig::new("OpenAI", "test", "https://unused.invalid/v1"),
            None,
        ));
        let events = Arc::new(Events::default());
        engine.set_event_sink(events.clone());
        Fixture {
            memory: LLMAgentMemory::new(Arc::new(engine)),
            kv,
            index,
            events,
        }
    }

    fn with_variables() -> AgentMemoryConfig {
        AgentMemoryConfig {
            mem_variables: vec![Param::string("姓名", "用户姓名", false)],
            ..AgentMemoryConfig::default()
        }
    }

    fn decode_keyword(keywords: &Map<String, Value>, key: &str) -> Value {
        serde_json::from_str(keywords[key].as_str().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn writes_and_recalls_real_engine_memories_with_dynamic_identity() {
        let f = fixture().await;
        let config = with_variables();
        assert!(Arc::ptr_eq(f.memory.engine(), f.memory.clone().engine()));
        f.memory
            .write_messages(
                Some("我的姓名是小明"),
                Some("你好，小明"),
                "alice",
                "scope-a",
                "session-a",
                &config,
            )
            .await
            .unwrap();

        let stored = f
            .memory
            .engine()
            .get_recent_messages(RecentMessagesRequest {
                user_id: "alice",
                scope_id: "scope-a",
                session_id: "session-a",
                num: 10,
            })
            .await
            .unwrap();
        assert_eq!(stored.len(), 2);
        let roles: Vec<_> = stored.iter().map(|message| message.role.as_str()).collect();
        assert!(roles.contains(&"user") && roles.contains(&"assistant"));

        let keywords = f
            .memory
            .recall("小明", "alice", "scope-a", &config)
            .await
            .unwrap();
        assert_eq!(
            decode_keyword(&keywords, "sys_memory_variables"),
            json!({"姓名":"小明"})
        );
        let contents = decode_keyword(&keywords, "sys_long_term_memory");
        assert_eq!(
            contents,
            json!([
                "用户画像记忆：",
                "小明 的姓名是小明",
                "摘要记忆：",
                "小明 介绍自己的姓名"
            ])
        );
        for (user, scope) in [("bob", "scope-a"), ("alice", "scope-b")] {
            let keywords = f.memory.recall("小明", user, scope, &config).await.unwrap();
            assert!(!keywords.contains_key("sys_memory_variables"));
            assert_eq!(decode_keyword(&keywords, "sys_long_term_memory"), json!([]));
        }
        let other_session = f
            .memory
            .engine()
            .get_recent_messages(RecentMessagesRequest {
                user_id: "alice",
                scope_id: "scope-a",
                session_id: "session-b",
                num: 10,
            })
            .await
            .unwrap();
        assert!(other_session.is_empty());
        let events = f.events.0.lock().unwrap();
        let added = events
            .iter()
            .find(|(kind, _)| *kind == MemoryEvent::Added)
            .unwrap();
        assert_eq!(added.1["session_id"], "session-a");
        assert_eq!(
            added.1["agent_config"],
            serde_json::to_value(&config).unwrap()
        );
    }

    #[tokio::test]
    async fn recall_limits_filters_variables_and_obeys_each_bucket_switch() {
        let f = fixture().await;
        f.kv.set(
            "user_var/alice/scope-a/姓名",
            &RedisValue::from_string("小明"),
        )
        .unwrap();
        f.kv.set(
            "user_var/alice/scope-a/secret",
            &RedisValue::from_string("hidden"),
        )
        .unwrap();
        let documents: Vec<_> = (0..12)
            .map(|n| MemoryDoc {
                id: format!("fragment-{n}"),
                text: format!("tea fragment {n}"),
                type_: MemoryType::UserProfile.as_str().into(),
                timestamp: Utc::now(),
                fields: BTreeMap::new(),
            })
            .chain((0..7).map(|n| MemoryDoc {
                id: format!("summary-{n}"),
                text: format!("tea summary {n}"),
                type_: MemoryType::Summary.as_str().into(),
                timestamp: Utc::now(),
                fields: BTreeMap::new(),
            }))
            .collect();
        f.index
            .add_memories("alice", "scope-a", &documents)
            .await
            .unwrap();
        let mut config = with_variables();
        let keywords = f
            .memory
            .recall("tea", "alice", "scope-a", &config)
            .await
            .unwrap();
        assert_eq!(
            decode_keyword(&keywords, "sys_memory_variables"),
            json!({"姓名":"小明"})
        );
        let contents = decode_keyword(&keywords, "sys_long_term_memory");
        assert_eq!(
            contents.as_array().unwrap().len(),
            17,
            "10 fragments, 5 summaries, 2 labels"
        );

        config.enable_user_profile = false;
        config.enable_semantic_memory = false;
        config.enable_episodic_memory = false;
        let keywords = f
            .memory
            .recall("tea", "alice", "scope-a", &config)
            .await
            .unwrap();
        let contents = decode_keyword(&keywords, "sys_long_term_memory");
        assert_eq!(contents.as_array().unwrap().len(), 6);
        assert_eq!(contents[0], "摘要记忆：");

        config.enable_summary_memory = false;
        let keywords = f
            .memory
            .recall("tea", "alice", "scope-a", &config)
            .await
            .unwrap();
        assert_eq!(decode_keyword(&keywords, "sys_long_term_memory"), json!([]));
        config.enable_long_term_mem = false;
        let keywords = f
            .memory
            .recall("tea", "alice", "scope-a", &config)
            .await
            .unwrap();
        assert!(!keywords.contains_key("sys_long_term_memory"));
        assert!(keywords.contains_key("sys_memory_variables"));
    }

    #[tokio::test]
    async fn missing_identity_or_disabled_memory_does_not_touch_the_engine() {
        // An uninitialized engine would fail if any memory API were called.
        let memory = LLMAgentMemory::new(Arc::new(LongTermMemory::new()));
        let disabled = AgentMemoryConfig {
            enable_long_term_mem: false,
            ..AgentMemoryConfig::default()
        };
        for (user, scope, config) in [
            ("alice", "scope-a", &disabled),
            ("", "scope-a", &AgentMemoryConfig::default()),
            ("alice", "", &AgentMemoryConfig::default()),
        ] {
            assert!(memory
                .recall("question", user, scope, config)
                .await
                .unwrap()
                .is_empty());
            memory
                .write_messages(Some("question"), Some("answer"), user, scope, "s", config)
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn variable_errors_propagate_but_search_errors_become_empty_context() {
        let memory = LLMAgentMemory::new(Arc::new(LongTermMemory::new()));
        assert!(memory
            .recall("query", "alice", "scope-a", &with_variables())
            .await
            .is_err());
        let keywords = memory
            .recall("query", "alice", "scope-a", &AgentMemoryConfig::default())
            .await
            .unwrap();
        assert_eq!(decode_keyword(&keywords, "sys_long_term_memory"), json!([]));
    }
}
