//! 从公开门面验证双工 Agent 的标准调用、共享会话和任务生命周期。
use super::*;
use async_trait::async_trait;
use futures::StreamExt;
use openjiuwen_core::agents::{
    rail::{AgentCallbackContext, AgentCallbackEvent as Event, AgentRail},
    AgentCallback, BaseAgent, PromptSection,
};
use std::sync::Mutex;

#[path = "runner_bridge.rs"]
mod runner_bridge;

#[derive(Default)]
struct Events(Mutex<Vec<Event>>);

#[async_trait]
impl AgentCallback for Events {
    async fn fire(&self, ctx: &AgentCallbackContext<'_>) {
        let agent = ctx.agent.unwrap().as_base_agent().unwrap();
        assert_eq!(agent.card().id(), "base-bridge");
        assert_eq!(
            ctx.invocation.conversation_id.as_deref(),
            Some("base-scope")
        );
        assert_eq!(ctx.invocation.query_payload.as_ref().unwrap()["custom"], 12);
        self.0.lock().unwrap().push(ctx.event.unwrap());
    }
}

struct PromptRail(String);

#[async_trait]
impl AgentRail for PromptRail {
    fn prompt_sections(&self) -> Vec<PromptSection> {
        vec![PromptSection::single("cn", "identity", &self.0, 0)]
    }

    async fn before_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        ctx.inputs["query"] = json!("重写请求");
    }

    async fn after_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        ctx.inputs["result"]["checked"] = json!(true);
    }
}

#[tokio::test]
async fn base_agent_callbacks_and_rail_resources_survive_factory_clones() {
    let (mut host, listener) = named_host("base-bridge", false).await;
    let agent = Arc::make_mut(&mut host);
    let events = Arc::new(Events::default());
    let expected = [
        Event::BeforeInvoke,
        Event::BeforeModelCall,
        Event::AfterModelCall,
        Event::AfterInvoke,
        Event::InvokeCompleted,
    ];
    for event in expected {
        agent.register_callback(event, events.clone(), 0);
    }
    let rail: Box<dyn AgentRail> = Box::new(PromptRail("临时指令".into()));
    let key = rail.as_ref() as *const dyn AgentRail as *const () as usize;
    agent.register_rail(rail).await.unwrap();
    let factory = agent.agent_factory();
    let server = async {
        let (socket, request) = next_request(&listener).await;
        assert_eq!(request["messages"][0]["content"], "临时指令");
        assert_eq!(request["messages"][1]["content"], "重写请求");
        complete(socket, json!({"role":"assistant","content":"已完成"})).await;
    };
    let client = async {
        let mut instance = factory();
        let result = instance
            .invoke(
                json!({
                    "query":"初始请求", "conversation_id":"base-scope", "custom":12
                }),
                None,
            )
            .await
            .unwrap();
        assert_eq!(
            result,
            json!({"result_type":"answer","output":"已完成","checked":true})
        );
        assert_eq!(*events.0.lock().unwrap(), expected);
        instance.prompt_builder_mut().remove_section("identity");
        assert_eq!(instance.prompt_builder().build(), "");
        assert_eq!(agent.prompt_builder().build(), "临时指令");
    };
    timeout(Duration::from_secs(8), async {
        tokio::join!(server, client);
    })
    .await
    .unwrap();
    drop(factory);
    agent.unregister_rail_by_key(key).await.unwrap();
    assert_eq!(agent.prompt_builder().build(), "主机指令");
    assert!(agent.get_config().get("api_key").is_none());
    assert!(agent
        .configure(json!({"max_iterations":9999}))
        .await
        .is_err());
    agent
        .configure(json!({"system_prompt":"新指令"}))
        .await
        .unwrap();
    assert_eq!(agent.prompt_builder().build(), "新指令");
    agent.stop().await;
}

#[tokio::test]
async fn rail_can_supply_model_response_and_keep_state_for_only_one_call() {
    struct Answer;
    #[async_trait]
    impl AgentRail for Answer {
        async fn before_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
            assert!(ctx.extra.is_empty());
            if ctx.inputs["query"] == "直接结束" {
                ctx.request_force_finish(json!({"result_type":"answer","output":"短路"}));
            }
        }

        async fn before_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
            ctx.inputs["response"] = json!({"content":"由 Rail 提供"});
            ctx.extra.insert("seen".into(), json!(true));
        }

        async fn after_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
            if ctx.invocation.query.as_deref() == Some("模型调用") {
                assert_eq!(ctx.extra.get("seen"), Some(&json!(true)));
            }
        }
    }
    let (mut agent, _listener) = named_host("rail-model", false).await;
    let agent = Arc::make_mut(&mut agent);
    agent.register_rail(Box::new(Answer)).await.unwrap();
    for (query, expected) in [("模型调用", "由 Rail 提供"), ("直接结束", "短路")] {
        let reply = timeout(Duration::from_secs(5), agent.invoke(json!(query), None))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reply["output"], expected);
    }
    agent.stop().await;
}

#[tokio::test]
async fn invalid_input_is_an_invoke_error_or_one_error_frame() {
    let (agent, _) = named_host("invalid-bridge", false).await;
    let factory = agent.agent_factory();
    assert!(factory().invoke(json!({}), None).await.is_err());
    let frames: Vec<_> = factory().stream(json!("  "), None).collect().await;
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].type_, "error");
    assert_eq!(frames[0].payload["result_type"], "error");
    agent.stop().await;
}

#[cfg(feature = "tools-local")]
#[tokio::test]
async fn base_agent_uses_rail_tool_without_global_registration() {
    use openjiuwen_core::tools::{LocalFunction, Tool, ToolCard};
    struct LocalRail;
    #[async_trait]
    impl AgentRail for LocalRail {
        fn tool_instances(&self) -> Vec<Arc<dyn Tool>> {
            let card = ToolCard::new("bridge_local", "bridge_local", "本轮工具");
            vec![Arc::new(LocalFunction::new(card, |args| {
                Ok(json!({"output":format!("执行{}",args["n"])}))
            }))]
        }

        async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
            assert_eq!(ctx.inputs["tool_name"], "bridge_local");
            ctx.inputs["tool_args"]["n"] = json!(42);
        }

        async fn after_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
            assert_eq!(ctx.inputs["tool_result"]["output"], "执行42");
            ctx.inputs["tool_result"]["output"] = json!("已检查42");
        }
    }
    let (mut agent, listener) = named_host("local-bridge", false).await;
    let agent = Arc::make_mut(&mut agent);
    agent.ability_manager_mut().allow_global_tools(false);
    let plain = agent.agent_factory();
    agent.register_rail(Box::new(LocalRail)).await.unwrap();
    let server = async {
        let (socket, request) = next_request(&listener).await;
        assert_eq!(request["tools"][0]["function"]["name"], "bridge_local");
        complete(socket, json!({"role":"assistant","tool_calls":[{
            "id":"local-1","type":"function","function":{"name":"bridge_local","arguments":"{\"n\":1}"}
        }]})).await;
        let (socket, request) = next_request(&listener).await;
        assert_eq!(request["messages"][3]["content"], "已检查42", "{request}");
        complete(socket, json!({"role":"assistant","content":"完成"})).await;
        let (socket, request) = next_request(&listener).await;
        assert!(request["tools"].is_null(), "{request}");
        complete(socket, json!({"role":"assistant","content":"无工具"})).await;
    };
    let client = async {
        let value = agent.invoke(json!("执行"), None).await.unwrap();
        assert_eq!(value["output"], "完成");
        let value = plain().invoke(json!("另一会话"), None).await.unwrap();
        assert_eq!(value["output"], "无工具");
    };
    timeout(Duration::from_secs(8), async {
        tokio::join!(server, client);
    })
    .await
    .unwrap();
    agent.stop().await;
}

#[tokio::test]
async fn tool_progress_uses_the_turn_stream_and_cannot_complete_the_turn() {
    use openjiuwen_core::{
        common::exception::BaseError,
        tools::{Tool, ToolCard, ToolSessionChannel},
    };

    struct Progress(ToolCard);

    #[async_trait]
    impl Tool for Progress {
        fn card(&self) -> &ToolCard {
            &self.0
        }

        async fn invoke_inner(&self, _: Value) -> Result<Value, BaseError> {
            panic!("标准调用应传递当前轮次的通道")
        }

        async fn invoke_with_channel(
            &self,
            channel: &dyn ToolSessionChannel,
            _: Value,
        ) -> Result<Value, BaseError> {
            assert_eq!(channel.channel_agent_id(), Some("bridge-progress"));
            assert_eq!(channel.channel_session_id(), "progress-scope");
            assert!(channel
                .emit_stream_chunk("answer", 0, json!({}))
                .await
                .is_err());
            for index in 0..1024 {
                channel
                    .emit_stream_chunk("tool_progress", index, json!({"part":index}))
                    .await
                    .unwrap();
            }
            Ok(json!({"output":"完成工具调用"}))
        }
    }

    let (mut agent, listener) = named_host("bridge-progress", false).await;
    let card = ToolCard::new("progress", "progress", "工具进度");
    Arc::make_mut(&mut agent)
        .ability_manager_mut()
        .add_tool(Arc::new(Progress(card)));
    let provider =
        async {
            let (socket, _) = next_request(&listener).await;
            complete(socket, json!({"role":"assistant","tool_calls":[{
            "id":"progress-1","type":"function","function":{"name":"progress","arguments":"{}"}
        }]})).await;
            let (socket, _) = next_request(&listener).await;
            complete(socket, json!({"role":"assistant","content":"最终答复"})).await;
        };
    let client = async {
        let mut stream = agent.agent_factory()().stream(
            json!({"query":"报告进度","conversation_id":"progress-scope"}),
            None,
        );
        for expected in 0..1024 {
            let frame = stream.next().await.unwrap();
            assert_eq!(frame.type_, "tool_progress");
            assert_eq!(frame.payload["part"], expected);
        }
        let mut terminal = Vec::new();
        while let Some(frame) = stream.next().await {
            if frame.type_ != "llm_output" {
                terminal.push(frame.type_);
            }
        }
        assert_eq!(terminal, ["answer"]);
    };
    timeout(Duration::from_secs(10), async {
        tokio::join!(provider, client);
    })
    .await
    .unwrap();
    agent.stop().await;
}
