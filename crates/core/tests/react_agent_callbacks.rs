//! 通过公开 API 验证 ReAct 消息写回、工具回调顺序与并发调度。
#![cfg(feature = "react_agent")]

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use tokio::time::Instant;

use async_trait::async_trait;
use futures::Stream;
use openjiuwen_core::agents::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentRail, SHARED_MODEL_CONTEXT_KEY,
};
use openjiuwen_core::agents::{
    AgentCard, BaseAgent, ReActAgent, ReActConfig, ReActExecutionOptions,
    EXTRA_TOOL_DISPATCHED_KEY, RAIL_ERROR_KIND_ABORT, RAIL_ERROR_KIND_CANCELLED,
    RAIL_ERROR_KIND_KEY, TOOL_DISPATCHED_KEY, TOOL_STAGE_KEY, TOOL_STAGE_RESULT_CONVERSION,
};
use openjiuwen_core::common::exception::{build_error, build_error_full, BaseError, StatusCode};
use openjiuwen_core::context::ModelContext;
use openjiuwen_core::models::{
    AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
    ModelClientConfig, ToolCall,
};
use openjiuwen_core::session::create_agent_session;
use openjiuwen_core::tools::{Tool, ToolCard, ToolInfo};
use serde_json::{json, Value};

fn enable_parallel_tools(agent: &mut ReActAgent) {
    let mut options = ReActExecutionOptions::default();
    options.parallel_tool_calls = true;
    agent.configure_execution(Some(options));
}

fn tool_card_with_policy(name: &str, parallel_safe: bool) -> ToolCard {
    let mut card = ToolCard::new(name, name, "");
    card.properties["parallel_safe"] = parallel_safe.into();
    card
}

#[derive(Clone)]
struct ScriptedClient {
    responses: Arc<Mutex<Vec<AssistantMessage>>>,
    seen_requests: Arc<Mutex<Vec<Vec<BaseMessage>>>>,
}

impl ScriptedClient {
    fn new(responses: Vec<AssistantMessage>) -> Self {
        Self {
            responses: Arc::new(Mutex::new(responses)),
            seen_requests: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

#[async_trait]
impl BaseModelClient for ScriptedClient {
    async fn invoke(
        &self,
        _model: &str,
        messages: &[BaseMessage],
        _tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        self.seen_requests.lock().unwrap().push(messages.to_vec());
        let mut queue = self.responses.lock().unwrap();
        if queue.is_empty() {
            Ok(AssistantMessage::new("done"))
        } else {
            Ok(queue.remove(0))
        }
    }

    fn stream(
        &self,
        _model: &str,
        messages: &[BaseMessage],
        _tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        self.seen_requests.lock().unwrap().push(messages.to_vec());
        let msg = {
            let mut queue = self.responses.lock().unwrap();
            if queue.is_empty() {
                AssistantMessage::new("done")
            } else {
                queue.remove(0)
            }
        };
        let chunk = AssistantMessageChunk {
            content: Some(msg.content_str()),
            reasoning_content: None,
            tool_calls: msg.tool_calls,
            usage_metadata: None,
            finish_reason: Some("stop".into()),
            prompt_token_ids: None,
            completion_token_ids: None,
            logprobs: None,
            role: Some("assistant".into()),
            name: msg.name,
            metadata: msg.metadata,
            parser_content: msg.parser_content,
        };
        Box::pin(futures::stream::iter(vec![Ok(chunk)]))
    }
}

fn msg(role: &str, text: &str) -> BaseMessage {
    BaseMessage {
        role: role.into(),
        content: Value::String(text.into()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

fn tool_call_reply(calls: Vec<ToolCall>) -> AssistantMessage {
    let mut m = AssistantMessage::new("");
    m.tool_calls = Some(calls);
    m
}

// =========================================================================
// 共享 ModelContext 与 BeforeModelCall 的消息写回
// =========================================================================

enum ContextMutationMode {
    AppendOnce,
    ClearAndAdd,
    ReplaceAll,
    AppendAndRewriteInputs { also_duplicate_in_inputs: bool },
}

struct ContextInjectRail {
    mode: ContextMutationMode,
}

#[async_trait]
impl AgentRail for ContextInjectRail {
    async fn before_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        let shared = ctx
            .invocation
            .get::<tokio::sync::Mutex<ModelContext>>(SHARED_MODEL_CONTEXT_KEY)
            .expect("SHARED_MODEL_CONTEXT_KEY must be present");
        match &self.mode {
            ContextMutationMode::AppendOnce => {
                let mut guard = shared.lock().await;
                guard
                    .add_messages(vec![msg("user", "[injected-diag]")])
                    .await;
            }
            ContextMutationMode::ClearAndAdd => {
                let mut guard = shared.lock().await;
                guard.clear_messages();
                guard.add_messages(vec![msg("user", "[after-clear]")]).await;
            }
            ContextMutationMode::ReplaceAll => {
                let mut guard = shared.lock().await;
                guard.set_messages(vec![msg("user", "[replaced-only]")]);
            }
            ContextMutationMode::AppendAndRewriteInputs {
                also_duplicate_in_inputs,
            } => {
                {
                    let mut guard = shared.lock().await;
                    guard
                        .add_messages(vec![msg("user", "[injected-both]")])
                        .await;
                }
                if let Some(arr) = ctx.inputs.get_mut("messages").and_then(Value::as_array_mut) {
                    arr.insert(
                        0,
                        serde_json::to_value(msg("system", "[rewritten-sys]")).unwrap(),
                    );
                    if *also_duplicate_in_inputs {
                        arr.push(serde_json::to_value(msg("user", "[injected-both]")).unwrap());
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn before_model_call_injects_into_current_request_invoke_and_stream() {
    for streaming in [false, true] {
        let client = ScriptedClient::new(vec![AssistantMessage::new("ok")]);
        let seen = client.seen_requests.clone();
        let mut agent = ReActAgent::new(AgentCard::new("context-inject", "context-inject", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        agent
            .register_rail(Box::new(ContextInjectRail {
                mode: ContextMutationMode::AppendOnce,
            }))
            .await
            .unwrap();

        let sid = format!("s-inject-{streaming}");
        let session = create_agent_session(Some(&sid), Some("context-inject"));
        let res = if streaming {
            agent
                .react_loop_stream_shared_session(&session, "hello", Default::default())
                .await
                .unwrap()
        } else {
            agent
                .react_loop_invoke_shared_session(&session, "hello", Default::default())
                .await
                .unwrap()
        };
        assert_eq!(res["output"], "ok");

        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 1);
        let contents: Vec<String> = reqs[0]
            .iter()
            .filter_map(|m| m.content.as_str().map(str::to_string))
            .collect();
        let injected_count = contents.iter().filter(|s| *s == "[injected-diag]").count();
        assert_eq!(
            injected_count, 1,
            "streaming={streaming}, contents={contents:?}"
        );
    }
}

#[tokio::test]
async fn full_window_truncation_clear_replace_and_both_modified() {
    // 1. Full window truncation (max_context_message_num = 2)
    {
        let client = ScriptedClient::new(vec![AssistantMessage::new("ok")]);
        let seen = client.seen_requests.clone();
        let mut cfg = ReActConfig::new();
        cfg.context_engine_config.max_context_message_num = 2;
        let mut agent =
            ReActAgent::with_config(AgentCard::new("context-window", "context-window", ""), cfg);
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        // 用真实的首轮问答填满窗口，再验证用户输入和回调追加各淘汰一条旧消息。
        let session = create_agent_session(Some("s-cap"), Some("context-window"));
        agent
            .react_loop_invoke_shared_session(&session, "prior", Default::default())
            .await
            .unwrap();
        agent
            .register_rail(Box::new(ContextInjectRail {
                mode: ContextMutationMode::AppendOnce,
            }))
            .await
            .unwrap();
        agent
            .react_loop_invoke_shared_session(&session, "turn-1", Default::default())
            .await
            .unwrap();
        let contents: Vec<String> = seen.lock().unwrap()[1]
            .iter()
            .filter_map(|m| m.content.as_str().map(str::to_string))
            .collect();
        assert_eq!(contents, vec!["turn-1", "[injected-diag]"]);
    }

    // 2. Clear + add
    {
        let client = ScriptedClient::new(vec![AssistantMessage::new("ok")]);
        let seen = client.seen_requests.clone();
        let mut agent = ReActAgent::new(AgentCard::new("context-clear", "context-clear", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        agent
            .register_rail(Box::new(ContextInjectRail {
                mode: ContextMutationMode::ClearAndAdd,
            }))
            .await
            .unwrap();
        let session = create_agent_session(Some("s-clr"), Some("context-clear"));
        agent
            .react_loop_invoke_shared_session(&session, "old-query", Default::default())
            .await
            .unwrap();
        let contents: Vec<String> = seen.lock().unwrap()[0]
            .iter()
            .filter_map(|m| m.content.as_str().map(str::to_string))
            .collect();
        assert_eq!(contents, vec!["[after-clear]"]);
    }

    // 3. Replace all
    {
        let client = ScriptedClient::new(vec![AssistantMessage::new("ok")]);
        let seen = client.seen_requests.clone();
        let mut agent = ReActAgent::new(AgentCard::new("context-replace", "context-replace", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        agent
            .register_rail(Box::new(ContextInjectRail {
                mode: ContextMutationMode::ReplaceAll,
            }))
            .await
            .unwrap();
        let session = create_agent_session(Some("s-rep"), Some("context-replace"));
        agent
            .react_loop_invoke_shared_session(&session, "old-query", Default::default())
            .await
            .unwrap();
        let contents: Vec<String> = seen.lock().unwrap()[0]
            .iter()
            .filter_map(|m| m.content.as_str().map(str::to_string))
            .collect();
        assert_eq!(contents, vec!["[replaced-only]"]);
    }

    // 4. Both ctx.inputs["messages"] and ModelContext modified (distinct & duplicate dedup)
    for dup in [false, true] {
        let client = ScriptedClient::new(vec![AssistantMessage::new("ok")]);
        let seen = client.seen_requests.clone();
        let mut agent = ReActAgent::new(AgentCard::new("context-merge", "context-merge", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        agent
            .register_rail(Box::new(ContextInjectRail {
                mode: ContextMutationMode::AppendAndRewriteInputs {
                    also_duplicate_in_inputs: dup,
                },
            }))
            .await
            .unwrap();
        let sid = format!("s-both-{dup}");
        let session = create_agent_session(Some(&sid), Some("context-merge"));
        agent
            .react_loop_invoke_shared_session(&session, "q", Default::default())
            .await
            .unwrap();
        let contents: Vec<String> = seen.lock().unwrap()[0]
            .iter()
            .filter_map(|m| m.content.as_str().map(str::to_string))
            .collect();
        assert_eq!(contents[0], "[rewritten-sys]");
        let count = contents.iter().filter(|s| *s == "[injected-both]").count();
        assert_eq!(count, 1, "dup={dup}, contents={contents:?}");
    }
}

// =========================================================================
// 工具异常分类及 OnToolException 与 AfterToolCall 的触发顺序
// =========================================================================

struct ConfigurableTool {
    card: ToolCard,
    calls: Arc<AtomicUsize>,
    behavior: Box<dyn Fn(Value) -> Result<Value, BaseError> + Send + Sync>,
    delay_ms: u64,
}

#[async_trait]
impl Tool for ConfigurableTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
        }
        (self.behavior)(inputs)
    }
}

struct RecordingToolRail {
    events: Arc<Mutex<Vec<(AgentCallbackEvent, Option<bool>)>>>,
    before_error: Option<Box<dyn Fn() -> BaseError + Send + Sync>>,
    force_finish_after_first: bool,
}

#[async_trait]
impl AgentRail for RecordingToolRail {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        match event {
            AgentCallbackEvent::BeforeToolCall => {
                self.events
                    .lock()
                    .unwrap()
                    .push((AgentCallbackEvent::BeforeToolCall, None));
                if let Some(mk) = &self.before_error {
                    return Err(mk());
                }
                Ok(())
            }
            AgentCallbackEvent::OnToolException => {
                let dispatched = ctx
                    .extra
                    .get(EXTRA_TOOL_DISPATCHED_KEY)
                    .and_then(Value::as_bool);
                self.events
                    .lock()
                    .unwrap()
                    .push((AgentCallbackEvent::OnToolException, dispatched));
                Ok(())
            }
            AgentCallbackEvent::AfterToolCall => {
                let dispatched = ctx
                    .extra
                    .get(EXTRA_TOOL_DISPATCHED_KEY)
                    .and_then(Value::as_bool);
                self.events
                    .lock()
                    .unwrap()
                    .push((AgentCallbackEvent::AfterToolCall, dispatched));
                if self.force_finish_after_first {
                    ctx.request_force_finish(
                        json!({"output": "stopped-by-rail", "result_type": "answer"}),
                    );
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[tokio::test]
async fn default_dispatch_keeps_json_text_and_one_terminal_event_per_call() {
    for streaming in [false, true] {
        let events = Arc::new(Mutex::new(Vec::new()));
        let client = ScriptedClient::new(vec![
            tool_call_reply(vec![
                ToolCall {
                    index: Some(0),
                    ..ToolCall::new("id1", "text", "{}")
                },
                ToolCall {
                    index: Some(1),
                    ..ToolCall::new("id2", "business", "{}")
                },
                ToolCall {
                    index: Some(2),
                    ..ToolCall::new("id3", "absent", "{}")
                },
            ]),
            AssistantMessage::new("done"),
        ]);
        let seen = client.seen_requests.clone();
        let mut agent = ReActAgent::new(AgentCard::new("legacy", "legacy", ""));
        agent.ability_manager_mut().allow_global_tools(false);
        for (name, value) in [
            ("text", json!("hello")),
            ("business", json!({"error":"sold out"})),
        ] {
            agent
                .ability_manager_mut()
                .add_tool(Arc::new(ConfigurableTool {
                    card: ToolCard::new(name, name, ""),
                    calls: Arc::new(AtomicUsize::new(0)),
                    behavior: Box::new(move |_| Ok(value.clone())),
                    delay_ms: 0,
                }));
        }
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        agent
            .register_rail(Box::new(RecordingToolRail {
                events: events.clone(),
                before_error: None,
                force_finish_after_first: false,
            }))
            .await
            .unwrap();
        let mut session = create_agent_session(None, Some("legacy"));
        if streaming {
            agent.react_loop_stream(&mut session, "move").await.unwrap();
        } else {
            agent.react_loop_invoke(&mut session, "move").await.unwrap();
        }
        use AgentCallbackEvent::{AfterToolCall, BeforeToolCall, OnToolException};
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                (BeforeToolCall, None),
                (AfterToolCall, None),
                (BeforeToolCall, None),
                (OnToolException, None),
                (BeforeToolCall, None),
                (OnToolException, None),
            ]
        );
        let requests = seen.lock().unwrap();
        let message = requests[1]
            .iter()
            .find(|msg| msg.tool_call_id.as_deref() == Some("id1"))
            .unwrap();
        assert_eq!(message.content, r#""hello""#);
    }
}

#[tokio::test]
async fn legacy_before_tool_stop_survives_a_nested_event() {
    struct StopFirst(Arc<AtomicUsize>);
    #[async_trait]
    impl AgentRail for StopFirst {
        async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
            if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
                ctx.request_force_finish(json!({"output": "stopped"}));
                // 嵌套事件会改变 ctx.event，但不能改变停止请求生效的阶段。
                ctx.fire(AgentCallbackEvent::AfterToolCall, None).await;
            } else {
                let _ = ctx.consume_force_finish();
            }
        }
    }

    for streaming in [false, true] {
        let mut agent = ReActAgent::new(AgentCard::new("stop", "stop", ""));
        let before = Arc::new(AtomicUsize::new(0));
        agent
            .register_rail(Box::new(StopFirst(before.clone())))
            .await
            .unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: ToolCard::new("move", "move", ""),
                calls: calls.clone(),
                behavior: Box::new(|_| Ok(json!("unexpected"))),
                delay_ms: 0,
            }));
        let batch = ["one", "two"]
            .into_iter()
            .enumerate()
            .map(|(index, id)| ToolCall {
                index: Some(index as u32),
                ..ToolCall::new(id, "move", "{}")
            })
            .collect();
        let client = ScriptedClient::new(vec![tool_call_reply(batch)]);
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let mut session = create_agent_session(None, Some("stop"));
        let result = if streaming {
            agent.react_loop_stream(&mut session, "go").await
        } else {
            agent.react_loop_invoke(&mut session, "go").await
        };
        assert_eq!(before.load(Ordering::SeqCst), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(result.unwrap(), json!({"output": "stopped"}));
    }
}

#[tokio::test]
async fn legacy_after_invoke_sees_the_last_tool_failure_and_retry_request() {
    struct Observe(Arc<Mutex<Vec<(Option<String>, bool)>>>);
    #[async_trait]
    impl AgentRail for Observe {
        async fn on_tool_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
            ctx.request_retry(0.0);
        }
        async fn after_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
            self.0
                .lock()
                .unwrap()
                .push((ctx.exception.clone(), ctx.retry_request.is_some()));
        }
    }

    for streaming in [false, true] {
        let mut config = ReActConfig::new();
        config.max_iterations = 1;
        let mut agent = ReActAgent::with_config(AgentCard::new("last", "last", ""), config);
        agent.ability_manager_mut().allow_global_tools(false);
        let client = ScriptedClient::new(vec![tool_call_reply(vec![ToolCall::new(
            "one", "absent", "{}",
        )])]);
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let seen = Arc::new(Mutex::new(Vec::new()));
        agent
            .register_rail(Box::new(Observe(seen.clone())))
            .await
            .unwrap();
        let mut session = create_agent_session(None, Some("last"));
        let result = if streaming {
            agent.react_loop_stream(&mut session, "go").await
        } else {
            agent.react_loop_invoke(&mut session, "go").await
        };
        assert_eq!(result.unwrap()["result_type"], "error");
        assert_eq!(
            *seen.lock().unwrap(),
            [(Some("Tool 'absent' not found".to_owned()), true)]
        );
    }
}

#[tokio::test]
async fn stream_model_hook_only_receives_provider_fields_on_the_shared_entry() {
    struct Observe(Arc<Mutex<Value>>);
    #[async_trait]
    impl AgentRail for Observe {
        async fn after_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
            *self.0.lock().unwrap() = ctx.inputs["response"].clone();
        }
    }

    for shared in [false, true] {
        let mut message = AssistantMessage::new("answer");
        message.name = Some("provider".into());
        message.metadata = Some(json!({"trace": 1}));
        message.parser_content = Some(json!({"parsed": true}));
        let mut agent = ReActAgent::new(AgentCard::new("stream", "stream", ""));
        agent.set_llm(Some(Model::with_client(
            Box::new(ScriptedClient::new(vec![message])),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let seen = Arc::new(Mutex::new(Value::Null));
        agent
            .register_rail(Box::new(Observe(seen.clone())))
            .await
            .unwrap();
        let mut session = create_agent_session(None, Some("stream"));
        if shared {
            agent
                .react_loop_stream_shared_session(&session, "go", Default::default())
                .await
                .unwrap();
        } else {
            agent.react_loop_stream(&mut session, "go").await.unwrap();
        }
        let response = seen.lock().unwrap();
        assert_eq!(response["content"], "answer");
        if shared {
            assert_eq!(response["name"], "provider");
            assert_eq!(response["metadata"], json!({"trace": 1}));
            assert_eq!(response["parser_content"], json!({"parsed": true}));
        } else {
            assert!(response["name"].is_null());
            assert!(response["metadata"].is_null());
            assert!(response.get("parser_content").is_none());
        }
    }
}

#[tokio::test]
async fn business_error_json_does_not_fire_on_tool_exception() {
    for streaming in [false, true] {
        let calls = Arc::new(AtomicUsize::new(0));
        let events = Arc::new(Mutex::new(Vec::new()));
        let client = ScriptedClient::new(vec![
            tool_call_reply(vec![ToolCall::new("tc1", "robot", r#"{"x": 1}"#)]),
            AssistantMessage::new("final"),
        ]);
        let mut agent = ReActAgent::new(AgentCard::new("tool-result", "tool-result", ""));
        agent.configure_execution(Some(ReActExecutionOptions::default()));
        agent.ability_manager_mut().allow_global_tools(false);
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: ToolCard::new("robot", "robot", "robot"),
                calls: calls.clone(),
                behavior: Box::new(|_| {
                    Ok(json!({"success": false, "error": "invalid params", "data": null}))
                }),
                delay_ms: 0,
            }));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        agent
            .register_rail(Box::new(RecordingToolRail {
                events: events.clone(),
                before_error: None,
                force_finish_after_first: false,
            }))
            .await
            .unwrap();

        let mut session = create_agent_session(Some("s-tool-result"), Some("tool-result"));
        let res = if streaming {
            agent.react_loop_stream(&mut session, "move").await.unwrap()
        } else {
            agent.react_loop_invoke(&mut session, "move").await.unwrap()
        };
        assert_eq!(res["output"], "final");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let evs = events.lock().unwrap().clone();
        assert_eq!(
            evs,
            vec![
                (AgentCallbackEvent::BeforeToolCall, None),
                (AgentCallbackEvent::AfterToolCall, Some(true)),
            ],
            "streaming={streaming}"
        );
    }
}

#[cfg(feature = "a2a_remote")]
#[tokio::test]
async fn remote_failure_preserves_cancellation_and_never_replays_an_unknown_outcome() {
    use openjiuwen_core::agents::{is_cancelled_error, EXTRA_TOOL_STAGE_KEY};
    use openjiuwen_core::remote_agent_access::{
        register_remote_agent, unregister_remote_agent, A2aCapableRemoteAgent, RemoteStreamFrame,
    };

    struct Remote {
        calls: AtomicUsize,
        streaming: bool,
    }
    #[async_trait]
    impl A2aCapableRemoteAgent for Remote {
        fn agent_id(&self) -> &str {
            "unconfirmed-action"
        }
        fn is_streaming_enabled(&self) -> bool {
            self.streaming
        }
        async fn invoke(
            &self,
            inputs: HashMap<String, Value>,
            _: f64,
        ) -> Result<HashMap<String, Value>, BaseError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if inputs.contains_key("cancel") {
                return Err(build_error_full(
                    StatusCode::AgentToolExecutionError,
                    "cancelled",
                    HashMap::new(),
                    Some(json!({RAIL_ERROR_KIND_KEY: RAIL_ERROR_KIND_CANCELLED})),
                ));
            }
            Err(build_error(
                StatusCode::AgentToolExecutionError,
                "response lost",
            ))
        }
        async fn invoke_streaming(
            &self,
            inputs: HashMap<String, Value>,
            _: futures::channel::mpsc::Sender<RemoteStreamFrame>,
        ) -> Result<HashMap<String, Value>, BaseError> {
            self.invoke(inputs, 0.0).await
        }
        async fn cancel_remote_task(&self, _: &str) -> Result<bool, BaseError> {
            Ok(false)
        }
        async fn stop(&self) -> Result<(), BaseError> {
            Ok(())
        }
    }

    struct Retry(Arc<AtomicUsize>);
    #[async_trait]
    impl AgentRail for Retry {
        async fn on_tool_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
            assert_eq!(ctx.extra[EXTRA_TOOL_STAGE_KEY], "dispatch_unknown");
            assert_eq!(ctx.extra[EXTRA_TOOL_DISPATCHED_KEY], true);
            self.0.fetch_add(1, Ordering::SeqCst);
            ctx.request_retry(0.0);
        }
    }

    for (stream, cancel) in [(false, false), (true, false), (false, true), (true, true)] {
        let remote = Arc::new(Remote {
            calls: AtomicUsize::new(0),
            streaming: stream,
        });
        let id = remote.agent_id();
        register_remote_agent(id, remote.clone());
        let card = AgentCard::new(id, id, "");
        let mut agent = ReActAgent::new(AgentCard::new("host", "host", ""));
        agent.configure_execution(Some(ReActExecutionOptions::default()));
        agent.ability_manager_mut().add_agent(card);
        let errors = Arc::new(AtomicUsize::new(0));
        agent
            .register_rail(Box::new(Retry(errors.clone())))
            .await
            .unwrap();
        let args = if cancel { r#"{"cancel":true}"# } else { "{}" };
        let call = ToolCall::new("call", id, args);
        agent.set_llm(Some(Model::with_client(
            Box::new(ScriptedClient::new(vec![tool_call_reply(vec![
                call.clone()
            ])])),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let mut session = create_agent_session(None, Some("host"));
        let result = if stream {
            agent.react_loop_stream(&mut session, "go").await
        } else {
            agent.react_loop_invoke(&mut session, "go").await
        };
        if cancel {
            assert!(is_cancelled_error(&result.unwrap_err()));
        } else {
            assert_eq!(result.unwrap()["output"], "done");
        }
        assert_eq!(remote.calls.load(Ordering::SeqCst), 1);
        assert_eq!(errors.load(Ordering::SeqCst), usize::from(!cancel));

        unregister_remote_agent(id);
    }
}

#[tokio::test]
async fn tool_err_fires_on_tool_exception_then_after_tool_call() {
    struct Redact;

    #[async_trait]
    impl AgentRail for Redact {
        async fn fire_mut(
            &self,
            event: AgentCallbackEvent,
            ctx: &mut AgentCallbackContext<'_>,
        ) -> Result<(), BaseError> {
            match event {
                AgentCallbackEvent::OnToolException => {
                    ctx.inputs["tool_msg"]["content"] = json!("redacted");
                }
                AgentCallbackEvent::AfterToolCall => {
                    assert_eq!(ctx.inputs["tool_msg"]["content"], "redacted");
                    ctx.inputs["tool_msg"]["content"] = json!("safe");
                }
                _ => {}
            }
            Ok(())
        }
    }

    for streaming in [false, true] {
        let calls = Arc::new(AtomicUsize::new(0));
        let events = Arc::new(Mutex::new(Vec::new()));
        let client = ScriptedClient::new(vec![
            tool_call_reply(vec![ToolCall::new("tc1", "robot", r#"{"x": 1}"#)]),
            AssistantMessage::new("recovered"),
        ]);
        let seen = client.seen_requests.clone();
        let mut agent = ReActAgent::new(AgentCard::new("tool-error", "tool-error", ""));
        agent.configure_execution(Some(ReActExecutionOptions::default()));
        agent.ability_manager_mut().allow_global_tools(false);
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: ToolCard::new("robot", "robot", "robot"),
                calls: calls.clone(),
                behavior: Box::new(|_| {
                    Err(build_error(
                        StatusCode::AgentToolExecutionError,
                        "driver crashed",
                    ))
                }),
                delay_ms: 0,
            }));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        agent
            .register_rail(Box::new(RecordingToolRail {
                events: events.clone(),
                before_error: None,
                force_finish_after_first: false,
            }))
            .await
            .unwrap();

        agent.register_rail(Box::new(Redact)).await.unwrap();
        let mut session = create_agent_session(Some("s-tool-error"), Some("tool-error"));
        let mut rx = session.take_stream_rx().unwrap();
        let res = if streaming {
            agent.react_loop_stream(&mut session, "move").await.unwrap()
        } else {
            agent.react_loop_invoke(&mut session, "move").await.unwrap()
        };
        assert_eq!(res["output"], "recovered");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                (AgentCallbackEvent::BeforeToolCall, None),
                (AgentCallbackEvent::OnToolException, Some(true)),
                (AgentCallbackEvent::AfterToolCall, Some(true)),
            ],
            "streaming={streaming}"
        );
        if streaming {
            let mut results = Vec::new();
            while let Ok(frame) = rx.try_recv() {
                assert!(!frame.payload.to_string().contains("driver crashed"));
                if frame.type_ == "tool_result" {
                    assert_eq!(frame.payload["tool_call_id"], "tc1");
                    results.push(frame.payload["tool_result"].clone());
                }
            }
            assert_eq!(results, vec![json!(r#"{"error":"safe"}"#)]);
        }
        let reqs = seen.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(reqs[1]
            .iter()
            .any(|m| m.role == "tool" && m.content == "safe"));
    }
}

#[tokio::test]
async fn before_tool_abort_infra_cancel_and_result_conversion() {
    for streaming in [false, true] {
        // A. SafetyRail AbortError: 0 exec, 1 OnToolException, 1 AfterToolCall, feeds ToolMessage
        {
            let calls = Arc::new(AtomicUsize::new(0));
            let events = Arc::new(Mutex::new(Vec::new()));
            let client = ScriptedClient::new(vec![
                tool_call_reply(vec![ToolCall::new("tc1", "robot", r#"{}"#)]),
                AssistantMessage::new("adjusted"),
            ]);
            let mut agent = ReActAgent::new(AgentCard::new("tool-abort", "tool-abort", ""));
            agent.configure_execution(Some(ReActExecutionOptions::default()));
            agent
                .ability_manager_mut()
                .add_tool(Arc::new(ConfigurableTool {
                    card: ToolCard::new("robot", "robot", ""),
                    calls: calls.clone(),
                    behavior: Box::new(|_| Ok(json!({"ok": true}))),
                    delay_ms: 0,
                }));
            agent.set_llm(Some(Model::with_client(
                Box::new(client),
                ModelClientConfig::new("OpenAI", "k", "http://localhost"),
                None,
            )));
            agent
                .register_rail(Box::new(RecordingToolRail {
                    events: events.clone(),
                    before_error: Some(Box::new(|| {
                        build_error_full(
                            StatusCode::AgentToolExecutionError,
                            "unsafe z floor",
                            HashMap::new(),
                            Some(json!({RAIL_ERROR_KIND_KEY: RAIL_ERROR_KIND_ABORT})),
                        )
                    })),
                    force_finish_after_first: false,
                }))
                .await
                .unwrap();
            let mut session = create_agent_session(Some("s-ab"), Some("tool-abort"));
            let res = if streaming {
                agent.react_loop_stream(&mut session, "go").await.unwrap()
            } else {
                agent.react_loop_invoke(&mut session, "go").await.unwrap()
            };
            assert_eq!(res["output"], "adjusted");
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            assert_eq!(
                *events.lock().unwrap(),
                vec![
                    (AgentCallbackEvent::BeforeToolCall, None),
                    (AgentCallbackEvent::OnToolException, Some(false)),
                    (AgentCallbackEvent::AfterToolCall, Some(false)),
                ]
            );
        }

        // B. Infra error in BeforeToolCall: 0 exec, 0 OnToolException, 0 AfterToolCall, returns Err
        {
            let calls = Arc::new(AtomicUsize::new(0));
            let events = Arc::new(Mutex::new(Vec::new()));
            let client = ScriptedClient::new(vec![tool_call_reply(vec![ToolCall::new(
                "tc1", "robot", r#"{}"#,
            )])]);
            let mut agent = ReActAgent::new(AgentCard::new("tool-infra", "tool-infra", ""));
            agent.configure_execution(Some(ReActExecutionOptions::default()));
            agent
                .ability_manager_mut()
                .add_tool(Arc::new(ConfigurableTool {
                    card: ToolCard::new("robot", "robot", ""),
                    calls: calls.clone(),
                    behavior: Box::new(|_| Ok(json!({"ok": true}))),
                    delay_ms: 0,
                }));
            agent.set_llm(Some(Model::with_client(
                Box::new(client),
                ModelClientConfig::new("OpenAI", "k", "http://localhost"),
                None,
            )));
            agent
                .register_rail(Box::new(RecordingToolRail {
                    events: events.clone(),
                    before_error: Some(Box::new(|| {
                        build_error_full(
                            StatusCode::AgentToolExecutionError,
                            "context build failed",
                            HashMap::new(),
                            Some(json!({RAIL_ERROR_KIND_KEY: "infra"})),
                        )
                    })),
                    force_finish_after_first: false,
                }))
                .await
                .unwrap();
            let mut session = create_agent_session(Some("s-inf"), Some("tool-infra"));
            let res = if streaming {
                agent.react_loop_stream(&mut session, "go").await
            } else {
                agent.react_loop_invoke(&mut session, "go").await
            };
            assert!(res.is_err());
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            assert_eq!(
                *events.lock().unwrap(),
                vec![(AgentCallbackEvent::BeforeToolCall, None)]
            );
        }

        // C. Result conversion error: 1 exec, 0 OnToolException, 1 AfterToolCall, returns Err (no replay)
        {
            let calls = Arc::new(AtomicUsize::new(0));
            let events = Arc::new(Mutex::new(Vec::new()));
            let client = ScriptedClient::new(vec![tool_call_reply(vec![ToolCall::new(
                "tc1", "robot", r#"{}"#,
            )])]);
            let mut agent =
                ReActAgent::new(AgentCard::new("tool-conversion", "tool-conversion", ""));
            agent.configure_execution(Some(ReActExecutionOptions::default()));
            agent
                .ability_manager_mut()
                .add_tool(Arc::new(ConfigurableTool {
                    card: ToolCard::new("robot", "robot", ""),
                    calls: calls.clone(),
                    behavior: Box::new(|_| {
                        Err(build_error_full(
                            StatusCode::AgentToolExecutionError,
                            "cannot serialize result",
                            HashMap::new(),
                            Some(json!({
                                TOOL_STAGE_KEY: TOOL_STAGE_RESULT_CONVERSION,
                                TOOL_DISPATCHED_KEY: true,
                                "raw_result": {"success": true},
                            })),
                        ))
                    }),
                    delay_ms: 0,
                }));
            agent.set_llm(Some(Model::with_client(
                Box::new(client),
                ModelClientConfig::new("OpenAI", "k", "http://localhost"),
                None,
            )));
            agent
                .register_rail(Box::new(RecordingToolRail {
                    events: events.clone(),
                    before_error: None,
                    force_finish_after_first: false,
                }))
                .await
                .unwrap();
            let mut session = create_agent_session(Some("s-rc"), Some("tool-conversion"));
            let res = if streaming {
                agent.react_loop_stream(&mut session, "go").await
            } else {
                agent.react_loop_invoke(&mut session, "go").await
            };
            assert!(res.is_err());
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                *events.lock().unwrap(),
                vec![
                    (AgentCallbackEvent::BeforeToolCall, None),
                    (AgentCallbackEvent::AfterToolCall, Some(true)),
                ]
            );
        }

        // D. Cancelled: 0 OnToolException, 0 AfterToolCall, returns Err
        {
            let events = Arc::new(Mutex::new(Vec::new()));
            let client = ScriptedClient::new(vec![tool_call_reply(vec![ToolCall::new(
                "tc1", "robot", r#"{}"#,
            )])]);
            let mut agent = ReActAgent::new(AgentCard::new("tool-cancel", "tool-cancel", ""));
            agent.configure_execution(Some(ReActExecutionOptions::default()));
            agent.set_llm(Some(Model::with_client(
                Box::new(client),
                ModelClientConfig::new("OpenAI", "k", "http://localhost"),
                None,
            )));
            agent
                .register_rail(Box::new(RecordingToolRail {
                    events: events.clone(),
                    before_error: Some(Box::new(|| {
                        build_error_full(
                            StatusCode::AgentToolExecutionError,
                            "cancelled",
                            HashMap::new(),
                            Some(json!({RAIL_ERROR_KIND_KEY: RAIL_ERROR_KIND_CANCELLED})),
                        )
                    })),
                    force_finish_after_first: false,
                }))
                .await
                .unwrap();
            let mut session = create_agent_session(Some("s-can"), Some("tool-cancel"));
            let res = if streaming {
                agent.react_loop_stream(&mut session, "go").await
            } else {
                agent.react_loop_invoke(&mut session, "go").await
            };
            assert!(res.is_err());
            assert_eq!(
                *events.lock().unwrap(),
                vec![(AgentCallbackEvent::BeforeToolCall, None)]
            );
        }
    }
}

// =========================================================================
// 并发工具调用与独占工具的执行顺序
// =========================================================================

#[derive(Default)]
struct RedirectMiddle(tokio::sync::Notify);

#[async_trait]
impl AgentRail for RedirectMiddle {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        if event == AgentCallbackEvent::BeforeToolCall {
            match ctx.inputs["tool_name"].as_str() {
                Some("alias") => {
                    // 后项先完成 before，此时还看不到独占屏障。
                    self.0.notified().await;
                    ctx.inputs["tool_name"] = json!("exclusive");
                }
                Some("last") => self.0.notify_one(),
                _ => {}
            }
        }
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn rewritten_exclusive_call_preserves_barrier_and_history_position() {
    let cfg = ReActConfig::new();
    let mut agent = ReActAgent::with_config(AgentCard::new("redirect", "redirect", ""), cfg);
    enable_parallel_tools(&mut agent);
    agent
        .register_rail(Box::new(RedirectMiddle::default()))
        .await
        .unwrap();
    let completed = Arc::new(Mutex::new(Vec::new()));
    for name in ["first", "alias", "exclusive", "last"] {
        let order = completed.clone();
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: tool_card_with_policy(name, name != "exclusive"),
                calls: Arc::new(AtomicUsize::new(0)),
                behavior: Box::new(move |_| {
                    order.lock().unwrap().push(name);
                    Ok(json!(name))
                }),
                delay_ms: 50,
            }));
    }
    let client = ScriptedClient::new(vec![
        tool_call_reply(vec![
            ToolCall::new("repeated", "first", "{}"),
            ToolCall::new("repeated", "alias", "{}"),
            ToolCall::new("repeated", "last", "{}"),
        ]),
        AssistantMessage::new("done"),
    ]);
    let seen = client.seen_requests.clone();
    agent.set_llm(Some(Model::with_client(
        Box::new(client),
        ModelClientConfig::new("OpenAI", "k", "http://localhost"),
        None,
    )));
    let mut session = create_agent_session(Some("s-redirect"), Some("redirect"));
    let start = Instant::now();
    agent.react_loop_invoke(&mut session, "go").await.unwrap();
    assert!(start.elapsed() >= Duration::from_millis(150));
    let expected = ["first", "exclusive", "last"];
    assert_eq!(completed.lock().unwrap().as_slice(), expected);
    let requests = seen.lock().unwrap();
    let calls = requests[1]
        .iter()
        .find_map(|m| m.tool_calls.as_ref())
        .unwrap();
    let names: Vec<_> = calls.iter().map(|call| call.name.as_str()).collect();
    assert_eq!(names, expected);
}

#[derive(Default)]
struct WaitForAudio(tokio::sync::Notify);

#[async_trait]
impl AgentRail for WaitForAudio {
    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if ctx.inputs["tool_name"] == "camera" {
            self.0.notified().await;
        }
    }

    async fn after_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if ctx.inputs["tool_name"] == "audio" {
            self.0.notify_one();
        }
    }
}

struct StopQueuedTool {
    prepared: tokio::sync::Notify,
    force_finish: bool,
}

#[async_trait]
impl AgentRail for StopQueuedTool {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        if event != AgentCallbackEvent::BeforeToolCall {
            return Ok(());
        }
        if ctx.inputs["tool_name"] == "second" {
            ctx.inputs["tool_name"] = json!("exclusive");
            self.prepared.notify_one();
            return Ok(());
        }
        self.prepared.notified().await;
        if self.force_finish {
            ctx.request_force_finish(json!({"output": "stopped", "result_type": "answer"}));
            return Ok(());
        }
        Err(build_error_full(
            StatusCode::AgentToolExecutionError,
            "cancelled",
            HashMap::new(),
            Some(json!({RAIL_ERROR_KIND_KEY: RAIL_ERROR_KIND_CANCELLED})),
        ))
    }
}

#[tokio::test(start_paused = true)]
async fn cancelled_or_force_finished_before_stops_queued_exclusive_tools() {
    for force_finish in [false, true] {
        let cfg = ReActConfig::new();
        let mut agent = ReActAgent::with_config(AgentCard::new("stop", "stop", ""), cfg);
        enable_parallel_tools(&mut agent);
        // 别名由前置回调处理，与其他用例写入的进程级工具表无关。
        agent.ability_manager_mut().allow_global_tools(false);
        agent
            .register_rail(Box::new(StopQueuedTool {
                prepared: tokio::sync::Notify::new(),
                force_finish,
            }))
            .await
            .unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: tool_card_with_policy("exclusive", false),
                calls: calls.clone(),
                behavior: Box::new(|_| Ok(json!("unexpected"))),
                delay_ms: 0,
            }));
        let client = ScriptedClient::new(vec![tool_call_reply(vec![
            ToolCall::new("one", "first", "{}"),
            ToolCall::new("two", "second", "{}"),
        ])]);
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let mut session = create_agent_session(Some("stop-group"), Some("stop"));
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            agent.react_loop_invoke(&mut session, "go"),
        )
        .await
        .expect("a stopped group must wake its queued members");
        if force_finish {
            assert_eq!(result.unwrap()["output"], "stopped");
        } else {
            assert!(result.unwrap_err().message().contains("cancelled"));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn independent_resources_can_finish_while_an_earlier_before_is_pending() {
    let cfg = ReActConfig::new();
    let mut agent = ReActAgent::with_config(AgentCard::new("resources", "resources", ""), cfg);
    enable_parallel_tools(&mut agent);
    agent
        .register_rail(Box::new(WaitForAudio::default()))
        .await
        .unwrap();
    let completed = Arc::new(Mutex::new(Vec::new()));
    for name in ["camera", "audio"] {
        let order = completed.clone();
        let mut card = ToolCard::new(name, name, "");
        card.properties = json!({"resource_key": name});
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card,
                calls: Arc::new(AtomicUsize::new(0)),
                behavior: Box::new(move |_| {
                    order.lock().unwrap().push(name);
                    Ok(json!(name))
                }),
                delay_ms: 0,
            }));
    }
    let client = ScriptedClient::new(vec![
        tool_call_reply(vec![
            ToolCall {
                index: Some(0),
                ..ToolCall::new("one", "camera", "{}")
            },
            ToolCall {
                index: Some(1),
                ..ToolCall::new("two", "audio", "{}")
            },
        ]),
        AssistantMessage::new("done"),
    ]);
    agent.set_llm(Some(Model::with_client(
        Box::new(client),
        ModelClientConfig::new("OpenAI", "k", "http://localhost"),
        None,
    )));
    let mut session = create_agent_session(Some("independent"), Some("resources"));
    tokio::time::timeout(
        Duration::from_secs(1),
        agent.react_loop_stream(&mut session, "go"),
    )
    .await
    .expect("camera before must not prevent audio after")
    .unwrap();
    assert_eq!(completed.lock().unwrap().as_slice(), ["audio", "camera"]);
}

#[cfg(feature = "multi_agent")]
#[tokio::test(start_paused = true)]
async fn active_p2p_dispatcher_enforces_local_tool_cards() {
    use openjiuwen_core::multi_agent::{
        team_runtime::CommunicableAgent, teams::hierarchical_msgbus::P2PAbilityManager,
    };
    for (exclusive, same_key) in [(false, false), (true, false), (false, true)] {
        let mut dispatch = P2PAbilityManager::new(CommunicableAgent::new());
        let in_flight = Arc::new(AtomicUsize::new(0));
        let counts_at_finish = Arc::new(Mutex::new(Vec::new()));
        for name in ["a", "b"] {
            let mut card = tool_card_with_policy(name, !exclusive || name == "b");
            if same_key {
                card.properties["resource_key"] = json!("camera");
            }
            // ConfigurableTool 在进入时递增计数。结束前记录仍在执行的调用数。
            let active = in_flight.clone();
            let counts = counts_at_finish.clone();
            dispatch.base_mut().add_tool(Arc::new(ConfigurableTool {
                card,
                calls: in_flight.clone(),
                behavior: Box::new(move |_| {
                    counts
                        .lock()
                        .unwrap()
                        .push(active.fetch_sub(1, Ordering::SeqCst));
                    Ok(json!("ok"))
                }),
                delay_ms: 1,
            }));
        }
        let client = ScriptedClient::new(vec![tool_call_reply(vec![
            ToolCall::new("a", "a", "{}"),
            ToolCall::new("b", "b", "{}"),
        ])]);
        let cfg = ReActConfig::new();
        let mut agent = ReActAgent::with_config(AgentCard::new("host", "host", ""), cfg);
        enable_parallel_tools(&mut agent);
        agent.set_tool_dispatch(Box::new(dispatch));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let mut session = create_agent_session(None, Some("host"));
        agent.react_loop_invoke(&mut session, "go").await.unwrap();
        let expected = if exclusive || same_key {
            [1, 1]
        } else {
            [2, 1]
        };
        assert_eq!(counts_at_finish.lock().unwrap().as_slice(), expected);
        assert_eq!(in_flight.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn global_tool_fallback_honors_exclusive_and_shared_resources() {
    use openjiuwen_core::{common::TagMatchStrategy, runner::Runner};

    let registry = Runner::global();
    let names = ["global_policy_camera", "global_policy_audio"];
    for (exclusive, same_key) in [(true, false), (false, true), (false, false)] {
        let calls = Arc::new(AtomicUsize::new(0));
        for name in names {
            let mut card = tool_card_with_policy(name, !exclusive || name == names[1]);
            if same_key {
                card.properties["resource_key"] = json!("device");
            }
            registry.write().await.add_tool(
                Arc::new(ConfigurableTool {
                    card,
                    calls: calls.clone(),
                    behavior: Box::new(|_| Ok(json!("ok"))),
                    delay_ms: 50,
                }),
                false,
            );
        }
        let mut agent = ReActAgent::new(AgentCard::new("host", "host", ""));
        enable_parallel_tools(&mut agent);
        let client = ScriptedClient::new(vec![tool_call_reply(vec![
            ToolCall::new("one", names[0], "{}"),
            ToolCall::new("two", names[1], "{}"),
        ])]);
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let mut session = create_agent_session(None, Some("host"));
        let start = Instant::now();
        agent.react_loop_invoke(&mut session, "go").await.unwrap();
        for name in names {
            registry
                .write()
                .await
                .remove_tool(name, &[], TagMatchStrategy::All, false)
                .unwrap();
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        // 暂停时钟只在所有任务等待定时器时推进。
        assert_eq!(
            start.elapsed() >= Duration::from_millis(100),
            exclusive || same_key
        );
    }
}

struct ParallelExtras;

#[async_trait]
impl AgentRail for ParallelExtras {
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        match event {
            AgentCallbackEvent::BeforeInvoke => {
                ctx.extra.insert("remove".into(), json!(true));
                ctx.invocation_state = Some(Arc::new(AtomicUsize::new(0)));
            }
            AgentCallbackEvent::AfterToolCall => {
                ctx.invocation_state
                    .as_ref()
                    .unwrap()
                    .downcast_ref::<AtomicUsize>()
                    .unwrap()
                    .fetch_add(1, Ordering::SeqCst);
                let name = ctx.inputs["tool_name"].clone();
                if name == "slow_a" {
                    ctx.extra.remove("remove");
                }
                ctx.extra.insert("last".into(), name);
            }
            AgentCallbackEvent::AfterInvoke => {
                let calls = ctx
                    .invocation_state
                    .as_ref()
                    .unwrap()
                    .downcast_ref::<AtomicUsize>()
                    .unwrap();
                assert_eq!(calls.load(Ordering::SeqCst), 2);
                assert!(!ctx.extra.contains_key("remove"));
                assert_eq!(ctx.extra["last"], "slow_b");
            }
            _ => {}
        }
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn serial_vs_parallel_tool_execution_and_exclusive_barrier() {
    // 1. Default Rust config is serial (parallel_tool_calls = false)
    // The first case uses an unconfigured agent and verifies serial execution.

    {
        let c1 = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::new(AtomicUsize::new(0));
        let client = ScriptedClient::new(vec![
            tool_call_reply(vec![
                ToolCall::new("t1", "slow_a", r#"{}"#),
                ToolCall::new("t2", "slow_b", r#"{}"#),
            ]),
            AssistantMessage::new("done"),
        ]);
        let mut agent = ReActAgent::new(AgentCard::new("serial", "serial", ""));
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: ToolCard::new("slow_a", "slow_a", ""),
                calls: c1.clone(),
                behavior: Box::new(|_| Ok(json!({"id": "a"}))),
                delay_ms: 80,
            }));
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: ToolCard::new("slow_b", "slow_b", ""),
                calls: c2.clone(),
                behavior: Box::new(|_| Ok(json!({"id": "b"}))),
                delay_ms: 80,
            }));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let mut session = create_agent_session(Some("s-ser"), Some("serial"));
        let start = Instant::now();
        agent.react_loop_invoke(&mut session, "go").await.unwrap();
        assert!(start.elapsed() >= Duration::from_millis(150));
        assert_eq!(c1.load(Ordering::SeqCst), 1);
        assert_eq!(c2.load(Ordering::SeqCst), 1);
    }

    // 2. Parallel mode runs parallel-safe tools concurrently & preserves ToolMessage order
    {
        let c1 = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::new(AtomicUsize::new(0));
        let client = ScriptedClient::new(vec![
            tool_call_reply(vec![
                ToolCall::new("id-first", "slow_a", r#"{}"#),
                ToolCall::new("id-second", "slow_b", r#"{}"#),
            ]),
            AssistantMessage::new("done"),
        ]);
        let seen = client.seen_requests.clone();
        let cfg = ReActConfig::new();
        let mut agent = ReActAgent::with_config(AgentCard::new("parallel", "parallel", ""), cfg);
        enable_parallel_tools(&mut agent);
        agent.register_rail(Box::new(ParallelExtras)).await.unwrap();
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: tool_card_with_policy("slow_a", true),
                calls: c1.clone(),
                behavior: Box::new(|_| Ok(json!({"id": "a"}))),
                delay_ms: 90,
            }));
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: tool_card_with_policy("slow_b", true),
                calls: c2.clone(),
                behavior: Box::new(|_| Ok(json!({"id": "b"}))),
                delay_ms: 40,
            }));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let mut session = create_agent_session(Some("s-par"), Some("parallel"));
        let start = Instant::now();
        agent.react_loop_invoke(&mut session, "go").await.unwrap();
        assert!(start.elapsed() < Duration::from_millis(125));
        let tool_ids: Vec<String> = seen.lock().unwrap()[1]
            .iter()
            .filter(|m| m.role == "tool")
            .filter_map(|m| m.tool_call_id.clone())
            .collect();
        assert_eq!(tool_ids, vec!["id-first", "id-second"]);
    }

    // 3. Non-parallel-safe tool acts as an exclusive barrier
    {
        let client = ScriptedClient::new(vec![
            tool_call_reply(vec![
                ToolCall::new("id-1", "excl_a", r#"{}"#),
                ToolCall::new("id-2", "excl_b", r#"{}"#),
            ]),
            AssistantMessage::new("done"),
        ]);
        let cfg = ReActConfig::new();
        let mut agent = ReActAgent::with_config(AgentCard::new("exclusive", "exclusive", ""), cfg);
        enable_parallel_tools(&mut agent);
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: tool_card_with_policy("excl_a", false),
                calls: Arc::new(AtomicUsize::new(0)),
                behavior: Box::new(|_| Ok(json!({"id": "a"}))),
                delay_ms: 70,
            }));
        agent
            .ability_manager_mut()
            .add_tool(Arc::new(ConfigurableTool {
                card: tool_card_with_policy("excl_b", false),
                calls: Arc::new(AtomicUsize::new(0)),
                behavior: Box::new(|_| Ok(json!({"id": "b"}))),
                delay_ms: 70,
            }));
        agent.set_llm(Some(Model::with_client(
            Box::new(client),
            ModelClientConfig::new("OpenAI", "k", "http://localhost"),
            None,
        )));
        let mut session = create_agent_session(Some("s-bar"), Some("exclusive"));
        let start = Instant::now();
        agent.react_loop_invoke(&mut session, "go").await.unwrap();
        assert!(start.elapsed() >= Duration::from_millis(130));
    }
}
