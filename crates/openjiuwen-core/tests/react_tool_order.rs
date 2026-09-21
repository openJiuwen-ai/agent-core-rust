//! Exercise core directly: no consumer-side sorting wrapper or live model.
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::{
    common::exception::BaseError,
    foundation::{
        llm::{
            AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
            ModelClientConfig, ToolCall,
        },
        tool::{tool_info::ToolInfo, LocalFunction, ToolCard},
    },
    session::session::create_agent_session,
    single_agent::{
        ability::{Ability, AbilityManager, BaseAbilityManager},
        agent_card::AgentCard,
        base::BaseAgent,
        react_agent::ReActAgent,
    },
};
use serde_json::json;

fn card(name: &str) -> ToolCard {
    ToolCard::new(name, name, &format!("description: {name}")).with_params(
        json!({"type": "object", "properties": {"value": {"type": "integer"}},
            "additionalProperties": true}),
    )
}

#[test]
fn tool_order_is_independent_of_registration_and_manager_instance() {
    let expected: Vec<_> = ["alpha", "middle", "zulu"]
        .map(|n| card(n).tool_info())
        .into();
    for order in [
        ["alpha", "middle", "zulu"],
        ["alpha", "zulu", "middle"],
        ["middle", "alpha", "zulu"],
        ["middle", "zulu", "alpha"],
        ["zulu", "alpha", "middle"],
        ["zulu", "middle", "alpha"],
    ] {
        for _ in 0..8 {
            let mut manager = BaseAbilityManager::new();
            assert!(manager.list_tool_info().is_empty());
            // Cover metadata, executable and generic ability registration.
            manager.add(card(order[0]));
            manager.add_tool(Arc::new(LocalFunction::new(card(order[1]), Ok)));
            manager.add_ability(Ability::Tool(card(order[2])));
            assert_eq!(manager.list_tool_info(), expected);
            assert_eq!(manager.list_tool_info(), expected);
            assert!(
                !manager
                    .add(ToolCard::new("other", "middle", "ignored"))
                    .added
            );
            assert_eq!(manager.list_tool_info(), expected);
            assert!(manager.remove("middle"));
            assert_eq!(
                manager.list_tool_info(),
                vec![expected[0].clone(), expected[2].clone()]
            );
            manager.add_tool(Arc::new(LocalFunction::new(card("middle"), Ok)));
            assert_eq!(manager.list_tool_info(), expected);
            manager.add_tool(Arc::new(LocalFunction::new(
                ToolCard::new("replacement", "middle", "new description"),
                Ok,
            )));
            let replaced = manager.list_tool_info();
            assert_eq!(replaced[1].name, "middle");
            assert_eq!(replaced[1].description, "new description");
        }
    }
}

#[test]
fn tool_order_uses_projected_name_and_stable_key_for_fallback_collisions() {
    let mut manager = BaseAbilityManager::new();
    manager.add(ToolCard::new("zulu", "", "fallback"));
    manager.add(card("middle"));
    manager.add(card("alpha"));
    assert_eq!(
        manager
            .list_tool_info()
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "middle", "zulu"]
    );
    // Existing APIs allow blank names to fall back to IDs. Preserve both cards
    // and make ties deterministic; sorting must not introduce deduplication.
    manager.add(card("zulu"));
    let infos = manager.list_tool_info();
    assert_eq!(infos.len(), 4);
    assert_eq!(infos[2].description, "fallback");
    assert_eq!(infos[3].description, "description: zulu");
}

struct OrderCheckingModel {
    calls: Arc<Mutex<usize>>,
}

impl OrderCheckingModel {
    fn reply(&self, messages: &[BaseMessage], tools: Option<&[ToolInfo]>) -> AssistantMessage {
        *self.calls.lock().unwrap() += 1;
        let expected: Vec<_> = ["alpha", "middle", "zulu"]
            .map(|n| card(n).tool_info())
            .into();
        assert_eq!(
            tools.expect("tools must reach the model on both rounds"),
            expected
        );
        let results: Vec<_> = messages.iter().filter(|m| m.role == "tool").collect();
        if results.is_empty() {
            // Deliberately reverse alphabetical order: schema sorting must not
            // change the model's requested execution or result-message order.
            AssistantMessage::with_tool_calls(
                "",
                vec![
                    ToolCall::new("call-z", "zulu", "{\"value\":3}"),
                    ToolCall::new("call-a", "alpha", "{\"value\":1}"),
                ],
            )
        } else {
            assert_eq!(results.len(), 2);
            assert_eq!(results[0].tool_call_id.as_deref(), Some("call-z"));
            assert_eq!(results[1].tool_call_id.as_deref(), Some("call-a"));
            assert_eq!(results[0].content_str(), "{\"value\":3}");
            assert_eq!(results[1].content_str(), "{\"value\":1}");
            AssistantMessage::new("ordered tools verified")
        }
    }
}

#[async_trait]
impl BaseModelClient for OrderCheckingModel {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        Ok(self.reply(messages, tools))
    }

    fn stream(
        &self,
        _: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let reply = self.reply(messages, tools);
        let mut chunk = AssistantMessageChunk::empty();
        chunk.content = reply.content.as_str().map(str::to_owned);
        chunk.tool_calls = reply.tool_calls;
        if let Some(calls) = chunk.tool_calls.as_mut() {
            for (index, call) in calls.iter_mut().enumerate() {
                call.index = Some(index as u32);
            }
        }
        chunk.finish_reason = reply.finish_reason;
        Box::pin(futures::stream::once(async move { Ok(chunk) }))
    }
}

async fn roundtrip(stream: bool) {
    for rotation in 0..6 {
        let mut agent = ReActAgent::new(AgentCard::new("tool-order", "test", "test"));
        let calls = Arc::new(Mutex::new(0));
        agent.set_llm(Some(Model::with_client(
            Box::new(OrderCheckingModel {
                calls: calls.clone(),
            }),
            ModelClientConfig::new("OpenAI", "unused", "http://unused"),
            None,
        )));
        let executions = Arc::new(Mutex::new(Vec::new()));
        let mut names = ["zulu", "alpha", "middle"];
        names.rotate_left(rotation % 3);
        if rotation >= 3 {
            names.reverse();
        }
        for name in names {
            let executions = executions.clone();
            agent
                .ability_manager_mut()
                .add_tool(Arc::new(LocalFunction::new(card(name), move |args| {
                    executions.lock().unwrap().push(name);
                    Ok(json!({"value": args["value"]}))
                })));
        }
        let mut session = create_agent_session(None, Some("tool-order"));
        if stream {
            let mut rx = session.take_stream_rx().unwrap();
            agent
                .react_loop_stream(&mut session, "use both tools")
                .await
                .unwrap();
            let mut output = String::new();
            while let Ok(chunk) = rx.try_recv() {
                output.push_str(&serde_json::to_string(&chunk).unwrap());
            }
            assert!(output.contains("ordered tools verified"), "{output}");
        } else {
            let reply = agent
                .react_loop_invoke(&mut session, "use both tools")
                .await
                .unwrap();
            assert_eq!(reply["output"], "ordered tools verified");
        }
        assert_eq!(*calls.lock().unwrap(), 2);
        assert_eq!(*executions.lock().unwrap(), ["zulu", "alpha"]);
    }
}

#[tokio::test]
async fn react_invoke_preserves_tool_order_through_result_roundtrip() {
    roundtrip(false).await;
}

#[tokio::test]
async fn react_stream_preserves_tool_order_through_result_roundtrip() {
    roundtrip(true).await;
}
