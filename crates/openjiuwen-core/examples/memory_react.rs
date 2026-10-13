//! 离线 ReAct 记忆示例：用脚本模型验证工具执行、下一轮召回和轮次同步。
//!
//! ```text
//! cargo run -p openjiuwen-core --example memory_react
//! cargo run -p openjiuwen-core --example memory_react -- --stream
//! cargo build -p jiuwen_memory --release
//! cargo run -p openjiuwen-core --example memory_react -- --plugin
//! ```
//!
//! `--plugin` 从当前目录的 `plugin.json` 与 `.openjiuwen.json` 加载 memory 槽。

use std::{pin::Pin, sync::Arc};

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::{
    agents::{AgentCard, BaseAgent, MemoryRail, ReActAgent},
    common::exception::BaseError,
    memory::external::{
        InMemoryMemoryProvider, MemoryProvider, PluginMemoryProvider, ProviderCallContext,
    },
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig, ToolCall,
    },
    session::create_agent_session,
    tools::ToolInfo,
};
use serde_json::json;

struct DemoModel;

impl DemoModel {
    fn answer(messages: &[BaseMessage], tools: Option<&[ToolInfo]>) -> AssistantMessage {
        assert!(tools
            .unwrap()
            .iter()
            .any(|tool| tool.name == "external_memory_remember"));
        let query = messages
            .iter()
            .rev()
            .find(|message| message.role == "user")
            .and_then(|message| message.content.as_str())
            .unwrap();
        if query == "Rust" {
            assert!(
                messages
                    .iter()
                    .any(|message| message.content.as_str().is_some_and(|text| {
                        text.contains("<memory-context>") && text.contains("I prefer Rust examples")
                    })),
                "prefetch must reach the actual model request"
            );
            AssistantMessage::new("You prefer Rust examples.")
        } else if messages.iter().any(|message| message.role == "tool") {
            assert!(messages.iter().any(|message| {
                message.role == "tool" && message.content.to_string().contains("Fact stored")
            }));
            AssistantMessage::new("Preference saved.")
        } else {
            let mut answer = AssistantMessage::new("");
            answer.tool_calls = Some(vec![ToolCall::new(
                "remember-1",
                "external_memory_remember",
                r#"{"content":"I prefer Rust examples"}"#,
            )]);
            answer
        }
    }
}

#[async_trait]
impl BaseModelClient for DemoModel {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        Ok(Self::answer(messages, tools))
    }

    fn stream(
        &self,
        _: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let answer = Self::answer(messages, tools);
        let mut chunk = AssistantMessageChunk::empty();
        chunk.content = Some(answer.content_str());
        chunk.tool_calls = answer.tool_calls;
        Box::pin(futures::stream::iter(vec![Ok(chunk)]))
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let provider: Arc<dyn MemoryProvider> = if args.iter().any(|arg| arg == "--plugin") {
        Arc::new(PluginMemoryProvider::from_openjiuwen_dir(".").await?)
    } else {
        Arc::new(InMemoryMemoryProvider::new())
    };
    let mut agent = ReActAgent::new(AgentCard::new("memory-demo", "Memory demo", ""));
    agent.set_llm(Some(Model::with_client(
        Box::new(DemoModel),
        ModelClientConfig::new("demo", "", ""),
        None,
    )));
    agent
        .register_rail(Box::new(MemoryRail::with_identity(
            provider.clone(),
            "user-1",
            "scope-1",
            "session-1",
        )))
        .await?;

    for query in ["Remember: I prefer Rust examples", "Rust"] {
        let result = if args.iter().any(|arg| arg == "--stream") {
            let mut session = create_agent_session(Some("session-1"), Some("memory-demo"));
            agent.react_loop_stream(&mut session, query).await?
        } else {
            agent
                .invoke(
                    json!({"query": query, "conversation_id": "session-1"}),
                    None,
                )
                .await?
        };
        println!("{query} -> {}", result["output"]);
        assert_eq!(result["result_type"], "answer");
    }
    assert!(provider
        .prefetch("Remember:", &ProviderCallContext::new())
        .await?
        .contains("Remember: I prefer Rust examples"));
    provider.on_session_end(&[]).await?;
    provider.shutdown().await?;
    println!(
        "PASS: memory tool execution, prefetch and AfterInvoke sync ({})",
        provider.name()
    );
    Ok(())
}
