//! ReActAgent's optional memory rail contract.
//!
//! Scripted clients verify memory is assembled through ordinary rails, without
//! memory configuration or a memory-specific lifecycle in ReActAgent.

#![cfg(all(
    feature = "react_agent",
    feature = "memory-longterm",
    feature = "store-sqlite"
))]

use std::{
    pin::Pin,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::{
    agents::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail, InvocationContext},
    agents::{AgentCard, BaseAgent, ReActAgent, ReActAgentMemoryRail, ReActConfig},
    common::{exception::BaseError, schema::Param},
    memory::{
        long_term::{LongTermMemory, RecentMessagesRequest},
        long_term_memory_contract::AgentMemoryConfig,
    },
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig,
    },
    session::create_agent_session,
    store::Embedding,
};
use serde_json::json;

struct ScriptedModel {
    seen: Arc<Mutex<Vec<Vec<BaseMessage>>>>,
    reply: String,
}

impl ScriptedModel {
    fn new(reply: impl Into<String>) -> (Self, Arc<Mutex<Vec<Vec<BaseMessage>>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                seen: seen.clone(),
                reply: reply.into(),
            },
            seen,
        )
    }
}

#[async_trait]
impl BaseModelClient for ScriptedModel {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[openjiuwen_core::tools::ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.seen.lock().unwrap().push(messages.to_vec());
        Ok(AssistantMessage::new(&self.reply))
    }

    fn stream(
        &self,
        _: &str,
        messages: &[BaseMessage],
        _: Option<&[openjiuwen_core::tools::ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        self.seen.lock().unwrap().push(messages.to_vec());
        let mut chunk = AssistantMessageChunk::empty();
        chunk.content = Some(self.reply.clone());
        Box::pin(futures::stream::once(async move { Ok(chunk) }))
    }
}

struct FixedEmbedding;

#[async_trait]
impl Embedding for FixedEmbedding {
    async fn embed_query(&self, _: &str) -> Result<Vec<f64>, BaseError> {
        Ok(vec![1.0, 0.0, 0.0, 0.0])
    }

    async fn embed_documents(
        &self,
        texts: &[String],
        _: Option<i64>,
    ) -> Result<Vec<Vec<f64>>, BaseError> {
        Ok(vec![vec![1.0, 0.0, 0.0, 0.0]; texts.len()])
    }

    fn dimension(&self) -> i64 {
        4
    }
}

fn model(reply: &str) -> (Model, Arc<Mutex<Vec<Vec<BaseMessage>>>>) {
    let (client, seen) = ScriptedModel::new(reply);
    (
        Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "unused", "https://unused.invalid/v1"),
            None,
        ),
        seen,
    )
}

fn rail_invocation(user_id: &str) -> InvocationContext {
    let mut invocation = InvocationContext::default();
    invocation.query_payload = Some(json!({"user_id": user_id}));
    invocation
}

fn config(id: &str) -> ReActConfig {
    let mut config = ReActConfig::new();
    config.model_name = "scripted".into();
    config.prompt_template = vec![json!({
        "role": "system",
        "content": format!("agent={id}")
    })];
    config
}

fn memory_rail(engine: Arc<LongTermMemory>) -> ReActAgentMemoryRail {
    let memory_config = AgentMemoryConfig {
        mem_variables: vec![Param::string("姓名", "用户姓名", false)],
        ..AgentMemoryConfig::default()
    };
    ReActAgentMemoryRail::new(engine).with_config("react-memory-test", memory_config)
}

fn long_term_write_rail(engine: Arc<LongTermMemory>) -> ReActAgentMemoryRail {
    ReActAgentMemoryRail::new(engine).with_config(
        "react-memory-write-error",
        AgentMemoryConfig {
            enable_long_term_mem: true,
            ..AgentMemoryConfig::default()
        },
    )
}

async fn register_memory(agent: &mut ReActAgent, rail: &ReActAgentMemoryRail) -> usize {
    let boxed: Box<dyn AgentRail> = Box::new(rail.clone());
    let key = (&*boxed as *const dyn AgentRail as *const ()) as usize;
    BaseAgent::register_rail(agent, boxed).await.unwrap();
    key
}

async fn memory_engine() -> Arc<LongTermMemory> {
    let (extractor, _) = model(
        r#"{"has_key_information":true,"variables":[{"variable_key":"姓名","variable_value":"小明"}],"summary":"小明介绍自己的姓名"}"#,
    );
    Arc::new(
        LongTermMemory::with_sqlite_store(":memory:", extractor, Arc::new(FixedEmbedding))
            .await
            .unwrap(),
    )
}

async fn seed_user_variable(engine: &Arc<LongTermMemory>, user_id: &str, name: &str) {
    let rail = memory_rail(engine.clone());
    let mut ctx = AgentCallbackContext::new();
    ctx.invocation.query = Some("我叫小明".into());
    ctx.invocation.query_payload = Some(json!({"user_id": user_id}));
    ctx.invocation.conversation_id = Some(format!("seed-{user_id}"));
    rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut ctx)
        .await
        .unwrap();
    ctx.inputs = json!({"result": "记住了"});
    rail.fire_mut(AgentCallbackEvent::InvokeCompleted, &mut ctx)
        .await
        .unwrap();
    rail.drain().await.unwrap();

    // update_variables intentionally only updates existing variables, so first
    // create the variable through the same extraction/write path as callers.
    engine
        .update_variables(
            &std::collections::BTreeMap::from([("姓名".into(), name.into())]),
            user_id,
            "react-memory-test",
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn react_agent_without_memory_keeps_the_normal_path() {
    let mut agent = ReActAgent::new(AgentCard::new("react-no-memory", "test", ""));
    let (llm, seen) = model("normal answer");
    agent.set_llm(Some(llm));
    let result = BaseAgent::invoke(
        &mut agent,
        json!({
            "query": "hello",
            "user_id": "alice",
            "conversation_id": "react-no-memory-session"
        }),
        None,
    )
    .await
    .unwrap();

    assert_eq!(result["output"], "normal answer");
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn registered_memory_rail_writes_and_recall_is_scoped_to_user() {
    let engine = memory_engine().await;
    let rail = memory_rail(engine.clone());
    let mut writer = ReActAgent::with_config(
        AgentCard::new("react-memory-writer", "test", ""),
        config("writer"),
    );
    register_memory(&mut writer, &rail).await;
    writer.set_llm(Some(model("记住了").0));
    let mut session = create_agent_session(Some("react-memory-write"), Some("react-memory-writer"));
    writer
        .react_loop_invoke_with_context(&mut session, "我叫小明", rail_invocation("alice"))
        .await
        .unwrap();
    rail.wait_for_memory().await.unwrap();

    assert_eq!(
        engine
            .get_variables(
                openjiuwen_core::memory::long_term::VariableNames::All,
                "alice",
                "react-memory-test",
            )
            .await
            .unwrap()["姓名"],
        Some("小明".to_string())
    );

    let (llm, seen) = model("召回成功");
    let mut reader = ReActAgent::with_config(
        AgentCard::new("react-memory-reader", "test", ""),
        config("reader"),
    );
    register_memory(&mut reader, &rail).await;
    reader.set_llm(Some(llm));
    let mut read_session =
        create_agent_session(Some("react-memory-read"), Some("react-memory-reader"));
    reader
        .react_loop_invoke_with_context(&mut read_session, "我叫什么？", rail_invocation("alice"))
        .await
        .unwrap();
    rail.wait_for_memory().await.unwrap();
    assert!(seen.lock().unwrap()[0]
        .iter()
        .any(|message| message.role == "system" && message.content_str().contains("姓名")));

    let (llm, other_seen) = model("没有召回");
    let mut other = ReActAgent::with_config(
        AgentCard::new("react-memory-other", "test", ""),
        config("other"),
    );
    register_memory(&mut other, &rail).await;
    other.set_llm(Some(llm));
    let mut other_session =
        create_agent_session(Some("react-memory-other-read"), Some("react-memory-other"));
    other
        .react_loop_invoke_with_context(&mut other_session, "我叫什么？", rail_invocation("bob"))
        .await
        .unwrap();
    rail.wait_for_memory().await.unwrap();
    assert!(!other_seen.lock().unwrap()[0]
        .iter()
        .any(|message| message.role == "system" && message.content_str().contains("小明")));
}

#[tokio::test]
async fn memory_rail_can_be_assembled_streamed_and_unregistered() {
    let engine = memory_engine().await;
    let rail = memory_rail(engine);
    let mut agent = ReActAgent::with_config(
        AgentCard::new("react-memory-rail", "test", ""),
        config("rail"),
    );
    let key = register_memory(&mut agent, &rail).await;

    agent.set_llm(Some(model("rail stored it").0));
    let mut write_session =
        create_agent_session(Some("react-memory-rail-write"), Some("react-memory-rail"));
    agent
        .react_loop_invoke_with_context(&mut write_session, "我叫小明", rail_invocation("alice"))
        .await
        .unwrap();
    rail.wait_for_memory().await.unwrap();

    let (llm, seen) = model("rail recalled it");
    agent.set_llm(Some(llm));
    let mut read_session =
        create_agent_session(Some("react-memory-rail-read"), Some("react-memory-rail"));
    agent
        .react_loop_stream_with_context(&mut read_session, "我叫什么？", rail_invocation("alice"))
        .await
        .unwrap();
    rail.wait_for_memory().await.unwrap();
    assert!(seen.lock().unwrap()[0]
        .iter()
        .any(|message| message.role == "system" && message.content_str().contains("小明")));

    agent.unregister_rail_by_key(key).await.unwrap();
    rail.wait_for_memory().await.unwrap();

    let (llm, after_clear) = model("rail disabled but agent works");
    agent.set_llm(Some(llm));
    // Reuse the read session to catch recalled system messages leaking into
    // persisted conversation history after the rail is removed.
    let result = agent
        .react_loop_invoke_with_context(&mut read_session, "hello", rail_invocation("alice"))
        .await
        .unwrap();
    assert_eq!(result["output"], "rail disabled but agent works");
    assert!(!after_clear.lock().unwrap()[0]
        .iter()
        .any(|message| message.content_str().contains("小明")));
}

#[tokio::test]
async fn unregister_memory_rail_by_key_disables_memory_and_keeps_agent_usable() {
    let rail = memory_rail(memory_engine().await);
    let mut agent = ReActAgent::with_config(
        AgentCard::new("react-memory-unregister", "test", ""),
        config("unregister"),
    );
    let key = register_memory(&mut agent, &rail).await;

    agent.unregister_rail_by_key(key).await.unwrap();

    agent.set_llm(Some(model("memory disabled; agent works").0));
    let mut session = create_agent_session(
        Some("react-memory-unregister"),
        Some("react-memory-unregister"),
    );
    let result = agent
        .react_loop_invoke_with_context(&mut session, "hello", rail_invocation("alice"))
        .await
        .unwrap();
    assert_eq!(result["output"], "memory disabled; agent works");
}

#[tokio::test]
async fn missing_user_id_skips_memory_without_breaking_react() {
    let mut agent = ReActAgent::with_config(
        AgentCard::new("react-memory-anonymous", "test", ""),
        config("anonymous"),
    );
    let rail = memory_rail(Arc::new(LongTermMemory::new()));
    register_memory(&mut agent, &rail).await;
    agent.set_llm(Some(model("anonymous answer").0));
    let mut session = create_agent_session(
        Some("react-memory-anonymous"),
        Some("react-memory-anonymous"),
    );
    let result = agent
        .react_loop_invoke_with_context(&mut session, "hello", rail_invocation(""))
        .await
        .unwrap();
    assert_eq!(result["output"], "anonymous answer");
    rail.wait_for_memory().await.unwrap();
}

struct OverrideFinalAnswer;

#[async_trait]
impl AgentRail for OverrideFinalAnswer {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        if event == AgentCallbackEvent::AfterInvoke {
            ctx.request_force_finish(json!({
                "result_type": "answer",
                "output": "final answer from hook",
            }));
        }
        Ok(())
    }
}

#[tokio::test]
async fn only_the_final_overridden_answer_is_written_for_invoke_and_stream() {
    let engine = memory_engine().await;
    let rail = memory_rail(engine.clone());
    for streaming in [false, true] {
        let session_id = format!("final-override-{streaming}");
        let mut agent = ReActAgent::with_config(
            AgentCard::new(&session_id, "test", ""),
            config("final-override"),
        );
        register_memory(&mut agent, &rail).await;
        BaseAgent::register_rail(&mut agent, Box::new(OverrideFinalAnswer))
            .await
            .unwrap();
        agent.set_llm(Some(model("model answer before override").0));
        let mut session = create_agent_session(Some(&session_id), Some(&session_id));
        let result = if streaming {
            agent
                .react_loop_stream_with_context(&mut session, "hello", rail_invocation("alice"))
                .await
        } else {
            agent
                .react_loop_invoke_with_context(&mut session, "hello", rail_invocation("alice"))
                .await
        }
        .unwrap();
        assert_eq!(result["output"], "final answer from hook");
        rail.wait_for_memory().await.unwrap();
        let messages = engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "alice",
                scope_id: "react-memory-test",
                session_id: &session_id,
                num: 10,
            })
            .await
            .unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content_str(), "hello");
        assert_eq!(messages[1].content_str(), "final answer from hook");
    }
}

#[tokio::test]
async fn recall_failure_allows_the_model_to_answer() {
    // 未初始化存储时，直接读取变量会失败，Rail 应当允许模型在缺少记忆时回答。
    let rail = memory_rail(Arc::new(LongTermMemory::new()));
    let recall_error = rail
        .engine()
        .get_variables(
            openjiuwen_core::memory::long_term::VariableNames::All,
            "alice",
            "react-memory-test",
        )
        .await
        .unwrap_err();
    for streaming in [false, true] {
        let session_id = format!("recall-error-{streaming}");
        let mut agent = ReActAgent::with_config(
            AgentCard::new(&session_id, "test", ""),
            config("recall-error"),
        );
        register_memory(&mut agent, &rail).await;
        let (llm, seen) = model("answer without memory");
        agent.set_llm(Some(llm));
        let mut session = create_agent_session(Some(&session_id), Some(&session_id));
        let result = if streaming {
            agent
                .react_loop_stream_with_context(&mut session, "hello", rail_invocation("alice"))
                .await
        } else {
            agent
                .react_loop_invoke_with_context(&mut session, "hello", rail_invocation("alice"))
                .await
        }
        .unwrap();
        assert_eq!(result["result_type"], "answer");
        assert_eq!(result["output"], "answer without memory");
        {
            let requests = seen.lock().unwrap();
            assert_eq!(requests.len(), 1);
            let messages = &requests[0];
            assert!(messages
                .iter()
                .any(|m| m.role == "user" && m.content_str() == "hello"));
            let prompt = messages
                .iter()
                .map(BaseMessage::content_str)
                .collect::<Vec<_>>()
                .join("\n");
            assert!(!prompt.contains("sys_memory_variables"));
            assert!(prompt.contains("sys_long_term_memory: []"));
            assert!(!prompt.contains(recall_error.message()));
        }

        // 同一个未初始化的存储也会导致后台写入失败，写入错误由调用方单独获取。
        rail.drain().await.unwrap_err();
    }
}

#[tokio::test]
async fn concurrent_agents_can_share_one_rail_without_sharing_user_recall() {
    let engine = memory_engine().await;
    for (user, name) in [("alice", "AliceOnly"), ("bob", "BobOnly")] {
        seed_user_variable(&engine, user, name).await;
    }
    let rail = memory_rail(engine);
    let mut alice = ReActAgent::with_config(
        AgentCard::new("shared-alice", "test", ""),
        config("shared-alice"),
    );
    let mut bob = ReActAgent::with_config(
        AgentCard::new("shared-bob", "test", ""),
        config("shared-bob"),
    );
    register_memory(&mut alice, &rail).await;
    register_memory(&mut bob, &rail).await;
    let (alice_model, alice_seen) = model("alice answer");
    let (bob_model, bob_seen) = model("bob answer");
    alice.set_llm(Some(alice_model));
    bob.set_llm(Some(bob_model));
    let (alice_result, bob_result) = tokio::join!(
        BaseAgent::invoke(
            &mut alice,
            json!({"query":"my name?","user_id":"alice","conversation_id":"shared-alice"}),
            None,
        ),
        BaseAgent::invoke(
            &mut bob,
            json!({"query":"my name?","user_id":"bob","conversation_id":"shared-bob"}),
            None,
        ),
    );
    alice_result.unwrap();
    bob_result.unwrap();
    rail.wait_for_memory().await.unwrap();
    for (seen, expected, forbidden) in [
        (alice_seen, "AliceOnly", "BobOnly"),
        (bob_seen, "BobOnly", "AliceOnly"),
    ] {
        let messages = seen.lock().unwrap();
        let prompt = messages[0]
            .iter()
            .map(BaseMessage::content_str)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(prompt.contains(expected));
        assert!(!prompt.contains(forbidden));
    }
}

#[tokio::test]
async fn rail_deduplicates_prompt_attachments_and_final_commits() {
    let engine = memory_engine().await;
    seed_user_variable(&engine, "alice", "小明").await;
    let rail = memory_rail(engine.clone());
    let mut ctx = AgentCallbackContext::new();
    ctx.invocation.query = Some("hello".into());
    ctx.invocation.query_payload = Some(json!({"user_id": "alice"}));
    ctx.invocation.conversation_id = Some("deduplicated".into());
    rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut ctx)
        .await
        .unwrap();
    ctx.inputs = json!({"messages":[
        {"role":"system","content":"original prompt"},
        {"role":"user","content":"hello"},
    ]});
    for _ in 0..2 {
        rail.fire_mut(AgentCallbackEvent::BeforeModelCall, &mut ctx)
            .await
            .unwrap();
    }
    let messages = ctx.inputs["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["content"], "original prompt");
    assert_eq!(messages[1]["metadata"]["rail_transient"], true);
    assert!(messages[1]["content"].as_str().unwrap().contains("小明"));
    ctx.inputs = json!({"result":{"result_type":"answer","output":"done"}});
    for _ in 0..2 {
        rail.fire_mut(AgentCallbackEvent::InvokeCompleted, &mut ctx)
            .await
            .unwrap();
    }
    rail.wait_for_memory().await.unwrap();
    let written = engine
        .get_recent_messages(RecentMessagesRequest {
            user_id: "alice",
            scope_id: "react-memory-test",
            session_id: "deduplicated",
            num: 10,
        })
        .await
        .unwrap();
    assert_eq!(written.len(), 2);
}

#[tokio::test]
async fn rail_accepts_plain_string_results_but_skips_error_results() {
    let engine = memory_engine().await;
    let rail = memory_rail(engine.clone());

    let mut answer_ctx = AgentCallbackContext::new();
    answer_ctx.invocation.query = Some("plain query".into());
    answer_ctx.invocation.query_payload = Some(json!({"user_id": "alice"}));
    answer_ctx.invocation.conversation_id = Some("plain-result".into());
    rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut answer_ctx)
        .await
        .unwrap();
    answer_ctx.inputs = json!({"result": "plain final answer"});
    rail.fire_mut(AgentCallbackEvent::InvokeCompleted, &mut answer_ctx)
        .await
        .unwrap();

    let mut error_ctx = AgentCallbackContext::new();
    error_ctx.invocation.query = Some("failed query".into());
    error_ctx.invocation.query_payload = Some(json!({"user_id": "alice"}));
    error_ctx.invocation.conversation_id = Some("error-result".into());
    rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut error_ctx)
        .await
        .unwrap();
    error_ctx.inputs = json!({
        "result": {"result_type": "error", "output": "model failed"}
    });
    rail.fire_mut(AgentCallbackEvent::InvokeCompleted, &mut error_ctx)
        .await
        .unwrap();

    rail.drain().await.unwrap();
    let plain = engine
        .get_recent_messages(RecentMessagesRequest {
            user_id: "alice",
            scope_id: "react-memory-test",
            session_id: "plain-result",
            num: 10,
        })
        .await
        .unwrap();
    assert_eq!(plain.len(), 2);
    assert_eq!(plain[0].content_str(), "plain query");
    assert_eq!(plain[1].content_str(), "plain final answer");

    let error = engine
        .get_recent_messages(RecentMessagesRequest {
            user_id: "alice",
            scope_id: "react-memory-test",
            session_id: "error-result",
            num: 10,
        })
        .await
        .unwrap();
    assert!(error.is_empty());
}

#[tokio::test]
async fn an_unconfigured_rail_is_a_safe_noop() {
    let engine = memory_engine().await;
    let rail = ReActAgentMemoryRail::new(engine.clone());
    let mut ctx = AgentCallbackContext::new();
    ctx.invocation.query = Some("query".into());
    ctx.invocation.query_payload = Some(json!({"user_id": "alice"}));
    ctx.invocation.conversation_id = Some("default-scope".into());
    rail.fire_mut(AgentCallbackEvent::BeforeInvoke, &mut ctx)
        .await
        .unwrap();
    ctx.inputs = json!({"result": "answer"});
    rail.fire_mut(AgentCallbackEvent::InvokeCompleted, &mut ctx)
        .await
        .unwrap();
    rail.drain().await.unwrap();
    let messages = engine
        .get_recent_messages(RecentMessagesRequest {
            user_id: "alice",
            scope_id: "react-memory-test",
            session_id: "default-scope",
            num: 10,
        })
        .await
        .unwrap();
    assert!(messages.is_empty());
}

#[tokio::test]
async fn drain_preserves_an_async_memory_write_failure() {
    let rail = long_term_write_rail(Arc::new(LongTermMemory::new()));
    let mut agent = ReActAgent::with_config(
        AgentCard::new("write-error", "test", ""),
        config("write-error"),
    );
    register_memory(&mut agent, &rail).await;
    agent.set_llm(Some(model("answer before failed memory write").0));
    let mut session = create_agent_session(Some("write-error"), Some("write-error"));
    let result = agent
        .react_loop_invoke_with_context(&mut session, "hello", rail_invocation("alice"))
        .await
        .unwrap();
    assert_eq!(result["output"], "answer before failed memory write");

    let error = rail.drain().await.unwrap_err();
    assert!(!error.message().is_empty());
    // The tracker consumes the error exactly once and remains usable for a
    // subsequent barrier call.
    rail.drain().await.unwrap();
}
