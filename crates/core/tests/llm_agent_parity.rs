//! Application-agent parity at the public API boundary.
//!
//! Scripted models exercise the actual agent/controller/tool/session path without
//! network dependencies. The ignored DeepSeek test is an explicit live check.

#![cfg(all(feature = "llm_agent", feature = "tools-local"))]

use std::{
    collections::HashSet,
    pin::Pin,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use openjiuwen_core::{
    agents::{
        create_llm_agent, BaseAgent, LLMAgent, LLMAgentConfig, LLMAgentWorkflow, LLMWorkflowOutput,
        LLMWorkflowSchema,
    },
    common::exception::{build_error, BaseError, StatusCode},
    models::{
        AssistantMessage, AssistantMessageChunk, BaseMessage, BaseModelClient, Model,
        ModelClientConfig, ModelRequestConfig, ToolCall,
    },
    session::{create_agent_session, OutputSchema, Session},
    tools::{LocalFunction, ToolCard, ToolInfo},
};
use serde_json::{json, Value};

#[derive(Clone)]
struct ModelCall {
    messages: Vec<BaseMessage>,
    tools: Vec<ToolInfo>,
}

type Reply = dyn Fn(usize, &[BaseMessage], &[ToolInfo]) -> AssistantMessage + Send + Sync;

struct ScriptedModel {
    seen: Arc<Mutex<Vec<ModelCall>>>,
    reply: Arc<Reply>,
}

impl ScriptedModel {
    fn handle(&self, messages: &[BaseMessage], tools: Option<&[ToolInfo]>) -> AssistantMessage {
        assert_complete_tool_protocol(messages);
        let tools = tools.unwrap_or_default();
        let index = {
            let mut calls = self.seen.lock().unwrap();
            let index = calls.len();
            calls.push(ModelCall {
                messages: messages.to_vec(),
                tools: tools.to_vec(),
            });
            index
        };
        (self.reply)(index, messages, tools)
    }
}

/// A real OpenAI-compatible provider rejects missing, repeated, or orphaned
/// tool responses before it can return the next assistant turn.
fn assert_complete_tool_protocol(messages: &[BaseMessage]) {
    let mut advertised = HashSet::new();
    let mut pending = HashSet::new();
    for message in messages {
        if message.role == "tool" {
            let id = message.tool_call_id.as_deref().expect("tool response id");
            assert!(
                pending.remove(id),
                "orphaned or repeated tool response {id}"
            );
        } else {
            assert!(
                pending.is_empty(),
                "unanswered tool calls before {}: {pending:?}",
                message.role
            );
            for call in message.tool_calls.as_deref().unwrap_or_default() {
                let id = call.id.as_deref().expect("advertised tool call id");
                assert!(advertised.insert(id), "tool call id reused: {id}");
                assert!(pending.insert(id));
            }
        }
    }
    assert!(
        pending.is_empty(),
        "unanswered tool calls at model request: {pending:?}"
    );
}

#[async_trait]
impl BaseModelClient for ScriptedModel {
    async fn invoke(
        &self,
        _: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        Ok(self.handle(messages, tools))
    }

    fn stream(
        &self,
        _: &str,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        let response = self.handle(messages, tools);
        // Split both ordinary output and tool arguments: the controller must
        // accumulate actual deltas before parsing or executing a tool call.
        let mut first = AssistantMessageChunk::empty();
        let mut last = AssistantMessageChunk::empty();
        if let Some(content) = response.content.as_str() {
            let (left, right) = split_text(content);
            first.content = Some(left.into());
            last.content = Some(right.into());
        }
        first.reasoning_content = Some("plan".into());
        last.reasoning_content = Some("ning".into());
        if let Some(calls) = response.tool_calls {
            let (heads, tails) = calls
                .into_iter()
                .enumerate()
                .map(|(index, mut call)| {
                    let (left, right) = split_text(&call.arguments);
                    let tail = ToolCall {
                        id: None,
                        type_: "function".into(),
                        name: String::new(),
                        arguments: right.into(),
                        index: Some(index as u32),
                    };
                    call.arguments = left.into();
                    call.index = Some(index as u32);
                    (call, tail)
                })
                .unzip();
            first.tool_calls = Some(heads);
            last.tool_calls = Some(tails);
        }
        last.finish_reason = response.finish_reason;
        Box::pin(futures::stream::iter([Ok(first), Ok(last)]))
    }
}

fn split_text(text: &str) -> (&str, &str) {
    let boundary = text
        .char_indices()
        .nth(text.chars().count() / 2)
        .map_or(text.len(), |(index, _)| index);
    text.split_at(boundary)
}

fn model(
    reply: impl Fn(usize, &[BaseMessage], &[ToolInfo]) -> AssistantMessage + Send + Sync + 'static,
) -> (Model, Arc<Mutex<Vec<ModelCall>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let model = Model::with_client(
        Box::new(ScriptedModel {
            seen: seen.clone(),
            reply: Arc::new(reply),
        }),
        ModelClientConfig::new("OpenAI", "unused", "https://unused.invalid/v1"),
        Some(ModelRequestConfig::new("scripted")),
    );
    (model, seen)
}

fn config(id: &str) -> LLMAgentConfig {
    LLMAgentConfig {
        id: id.into(),
        description: "public agent parity test".into(),
        prompt_template: vec![json!({"role":"system","content":"You are a helpful assistant."})],
        ..LLMAgentConfig::default()
    }
}

fn tool_card(name: &str) -> ToolCard {
    ToolCard::new(name, name, "test tool").with_params(json!({
        "type":"object", "properties":{"value":{"type":"integer"}},
        "required":["value"]
    }))
}

#[test]
fn construction_rejects_unsupported_controllers_and_nonpositive_constraints() {
    let mut cfg = config("invalid");
    cfg.controller_type = serde_json::from_value(json!("undefined")).unwrap();
    assert!(LLMAgent::new(cfg).is_err());
    let mut cfg = config("invalid");
    cfg.constrain.max_iteration = 0;
    assert!(LLMAgent::new(cfg).is_err());
    let mut cfg = config("invalid");
    cfg.constrain.reserved_max_chat_rounds = 0;
    assert!(LLMAgent::new(cfg).is_err());
}

#[test]
fn python_tool_name_configuration_and_typed_schemas_deserialize_together() {
    let cfg: LLMAgentConfig = serde_json::from_value(json!({
        "id":"python-config",
        "tools":["echo",{"name":"typed","description":"typed tool","parameters":{"type":"object","properties":{}}}]
    })).unwrap();
    assert_eq!(
        cfg.tools
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>(),
        ["echo", "typed"]
    );
    assert!(LLMAgent::new(cfg).is_ok());
}

#[tokio::test]
async fn configured_memory_without_an_injected_engine_is_disabled_by_default() {
    let mut cfg = config("default-without-memory");
    cfg.memory_scope_id = "configured_but_not_injected".into();
    cfg.agent_memory_config.mem_variables = vec![openjiuwen_core::common::schema::Param::string(
        "姓名",
        "用户姓名",
        false,
    )];
    assert!(cfg.agent_memory_config.enable_long_term_mem);
    let mut agent = LLMAgent::new(cfg).unwrap();
    assert!(agent.memory().is_none());
    assert!(agent.memory_rail().is_none());
    assert!(agent.controller().memory().is_none());
    let (llm, seen) = model(|_, _, _| AssistantMessage::new("runs without memory"));
    agent.set_model(llm);
    let result = agent
        .invoke(
            json!({"query":"hello","user_id":"alice","conversation_id":"default-without-memory"}),
            None,
        )
        .await
        .unwrap();
    assert_eq!(result["output"], "runs without memory");
    agent.wait_for_memory().await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(agent.memory().is_none());
    assert!(agent.memory_rail().is_none());
}

#[tokio::test]
async fn invoke_executes_all_tools_in_model_order_and_recovers_from_tool_failure() {
    let (llm, seen) = model(|round, messages, tools| {
        assert!(tools.iter().any(|tool| tool.name == "fails"));
        assert!(tools.iter().any(|tool| tool.name == "echo"));
        if round == 0 {
            AssistantMessage::with_tool_calls(
                "",
                vec![
                    ToolCall::new("call-fail", "fails", r#"{"value":7}"#),
                    ToolCall::new("call-echo", "echo", r#"{"value":42}"#),
                ],
            )
        } else {
            let results: Vec<_> = messages
                .iter()
                .filter(|message| message.role == "tool")
                .collect();
            assert_eq!(results.len(), 2);
            assert_eq!(results[0].tool_call_id.as_deref(), Some("call-fail"));
            assert!(
                results[0].content_str().contains("deliberate failure"),
                "{}",
                results[0].content_str()
            );
            assert_eq!(results[1].tool_call_id.as_deref(), Some("call-echo"));
            assert!(results[1].content_str().contains("42"));
            AssistantMessage::new("The result is 42.")
        }
    });
    let executed = Arc::new(Mutex::new(Vec::new()));
    let mut agent = LLMAgent::new(config("ordered-tools")).unwrap();
    agent.set_model(llm);
    let calls = executed.clone();
    agent
        .register_tool(Arc::new(LocalFunction::new(
            tool_card("fails"),
            move |_| {
                calls.lock().unwrap().push("fails");
                Err(build_error(StatusCode::ConfigError, "deliberate failure"))
            },
        )))
        .unwrap();
    let calls = executed.clone();
    agent
        .register_tool(Arc::new(LocalFunction::new(
            tool_card("echo"),
            move |args| {
                calls.lock().unwrap().push("echo");
                Ok(json!({"value":args["value"]}))
            },
        )))
        .unwrap();
    let output = agent
        .invoke(
            json!({"query":"run both", "conversation_id":"ordered"}),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        output,
        json!({"output":"The result is 42.","result_type":"answer"})
    );
    assert_eq!(*executed.lock().unwrap(), ["fails", "echo"]);
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].tools.len(), 2);
}

#[tokio::test]
async fn stream_emits_reasoning_text_and_one_final_answer() {
    let (llm, _) = model(|_, _, _| AssistantMessage::new("streamed answer"));
    let mut agent = LLMAgent::new(config("streaming")).unwrap();
    agent.set_model(llm);
    let chunks: Vec<_> = Box::new(agent)
        .stream(json!({"query":"hello","conversation_id":"streaming"}), None)
        .collect()
        .await;
    assert!(chunks.iter().any(|chunk| chunk.type_ == "llm_reasoning"));
    assert_eq!(
        chunks
            .iter()
            .filter(|chunk| chunk.type_ == "llm_output")
            .filter_map(|chunk| chunk.payload["output"].as_str())
            .collect::<String>(),
        "streamed answer"
    );
    let final_chunks: Vec<_> = chunks
        .iter()
        .filter(|chunk| chunk.type_ == "answer")
        .collect();
    assert_eq!(final_chunks.len(), 1);
    assert_eq!(final_chunks[0].payload["output"], "streamed answer");
}

#[tokio::test]
async fn max_iteration_returns_python_final_answer_instead_of_running_forever() {
    let (llm, seen) = model(|round, _, _| {
        AssistantMessage::with_tool_calls(
            "",
            vec![ToolCall::new(
                &format!("call-{round}"),
                "echo",
                r#"{"value":1}"#,
            )],
        )
    });
    let mut cfg = config("limited");
    cfg.constrain.max_iteration = 2;
    let mut agent = LLMAgent::new(cfg).unwrap();
    agent.set_model(llm);
    let executed = Arc::new(Mutex::new(0usize));
    let calls = executed.clone();
    agent
        .register_tool(Arc::new(LocalFunction::new(
            tool_card("echo"),
            move |value| {
                *calls.lock().unwrap() += 1;
                Ok(value)
            },
        )))
        .unwrap();
    let result = agent
        .invoke(
            json!({"query":"keep going","conversation_id":"limited"}),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        result,
        json!({"output":"Maximum iteration reached","result_type":"answer"})
    );
    assert_eq!(*executed.lock().unwrap(), 2);
    assert_eq!(seen.lock().unwrap().len(), 3);
    let second = agent
        .invoke(
            json!({"query":"continue","conversation_id":"limited"}),
            None,
        )
        .await
        .unwrap();
    assert_eq!(second["output"], "Maximum iteration reached");
    assert_eq!(*executed.lock().unwrap(), 4);
    assert_eq!(seen.lock().unwrap().len(), 6);
}

#[tokio::test]
async fn bounded_history_keeps_multi_tool_batches_complete_across_turns() {
    let (llm, seen) = model(|round, _, _| {
        if round == 0 {
            AssistantMessage::with_tool_calls(
                "",
                (0..3)
                    .map(|id| {
                        ToolCall::new(
                            &format!("batch-{id}"),
                            "echo",
                            &json!({"value":id}).to_string(),
                        )
                    })
                    .collect(),
            )
        } else {
            AssistantMessage::new(&format!("answer-{round}"))
        }
    });
    let mut cfg = config("bounded-history");
    cfg.constrain.reserved_max_chat_rounds = 1;
    let mut agent = LLMAgent::new(cfg).unwrap();
    agent.set_model(llm);
    agent
        .register_tool(Arc::new(LocalFunction::new(tool_card("echo"), Ok)))
        .unwrap();
    let first = agent
        .invoke(json!({"query":"first","conversation_id":"bounded"}), None)
        .await
        .unwrap();
    assert_eq!(first["output"], "answer-1");
    let second = agent
        .invoke(json!({"query":"second","conversation_id":"bounded"}), None)
        .await
        .unwrap();
    assert_eq!(second["output"], "answer-2");
    assert_eq!(seen.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn content_fallback_prompt_updates_and_conversation_history_reach_the_model() {
    let (llm, seen) = model(|_, messages, _| {
        let query = messages
            .iter()
            .rev()
            .find(|message| message.role == "user")
            .unwrap()
            .content_str();
        AssistantMessage::new(&format!("answer: {query}"))
    });
    let mut agent = LLMAgent::new(config("history")).unwrap();
    agent.set_model(llm);
    agent.set_prompt_template(vec![
        json!({"role":"system","content":"Updated instructions."}),
    ]);
    let first = agent
        .invoke(
            json!({"content":"first question","conversation_id":"history-a"}),
            None,
        )
        .await
        .unwrap();
    assert_eq!(first["output"], "answer: first question");
    agent
        .invoke(
            json!({"query":"second question","conversation_id":"history-a"}),
            None,
        )
        .await
        .unwrap();
    agent
        .invoke(
            json!({"query":"isolated question","conversation_id":"history-b"}),
            None,
        )
        .await
        .unwrap();
    let calls = seen.lock().unwrap();
    assert!(calls[0].messages.iter().any(
        |message| message.role == "system" && message.content_str() == "Updated instructions."
    ));
    assert!(calls[1]
        .messages
        .iter()
        .any(|message| message.role == "user" && message.content_str() == "first question"));
    assert!(calls[1]
        .messages
        .iter()
        .any(|message| message.role == "assistant"
            && message.content_str() == "answer: first question"));
    assert!(!calls[2]
        .messages
        .iter()
        .any(|message| message.content_str() == "first question"));
}

struct QuestionWorkflow {
    inputs: Mutex<Vec<Value>>,
}

#[async_trait]
impl LLMAgentWorkflow for QuestionWorkflow {
    async fn execute(&self, inputs: Value, _: &Session) -> Result<LLMWorkflowOutput, BaseError> {
        let mut calls = self.inputs.lock().unwrap();
        calls.push(inputs.clone());
        if calls.len() == 1 {
            Ok(LLMWorkflowOutput::interrupted(vec![OutputSchema::new(
                "__interaction__",
                0,
                json!({"id":"choose-color","value":{"question":"Choose a color"}}),
            )]))
        } else {
            assert_eq!(inputs["user_inputs"]["choose-color"], "blue");
            Ok(LLMWorkflowOutput::completed(json!({"color":"blue"})))
        }
    }
}

#[tokio::test]
async fn factory_registers_tools_and_workflows_and_removal_updates_model_schemas() {
    let workflow = Arc::new(QuestionWorkflow {
        inputs: Mutex::new(Vec::new()),
    });
    let schema = LLMWorkflowSchema {
        id: "factory.workflow".into(),
        version: "1".into(),
        name: "choose".into(),
        ..LLMWorkflowSchema::default()
    };
    let echo = Arc::new(LocalFunction::new(tool_card("echo"), Ok));
    let mut agent =
        create_llm_agent(config("factory"), vec![(schema, workflow)], vec![echo]).unwrap();
    let (llm, seen) = model(|round, _, tools| {
        let names: HashSet<_> = tools.iter().map(|tool| tool.name.as_str()).collect();
        if round == 0 {
            assert_eq!(names, HashSet::from(["choose", "echo"]));
        } else {
            assert!(
                names.is_empty(),
                "removed resources remain advertised: {names:?}"
            );
        }
        AssistantMessage::new("ok")
    });
    agent.set_model(llm);
    agent
        .invoke(
            json!({"query":"show resources","conversation_id":"factory"}),
            None,
        )
        .await
        .unwrap();
    assert!(agent.remove_tool("echo"));
    assert!(!agent.remove_tool("echo"));
    assert!(agent.remove_workflow("choose"));
    assert!(!agent.remove_workflow("choose"));
    assert!(agent.config().tools.is_empty());
    assert!(agent.config().workflows.is_empty());
    agent
        .invoke(
            json!({"query":"after removal","conversation_id":"factory"}),
            None,
        )
        .await
        .unwrap();
    assert_eq!(seen.lock().unwrap().len(), 2);
}

async fn workflow_interruption_resumes_remaining_tasks(explicit_input: bool) {
    let (llm, seen) = model(move |round, messages, tools| {
        assert!(tools.iter().any(|tool| tool.name == "choose"));
        if round == 0 || (!explicit_input && round == 1) {
            let mut tasks = Vec::new();
            if round == 0 {
                tasks.push(ToolCall::new(
                    "completed-before-interrupt",
                    "prefix",
                    r#"{"value":7}"#,
                ));
            }
            tasks.push(ToolCall::new(
                &format!("workflow-{round}"),
                "<choose>",
                r#"{"value":1}"#,
            ));
            tasks.push(ToolCall::new(
                &format!("sibling-{round}"),
                "echo",
                r#"{"value":42}"#,
            ));
            AssistantMessage::with_tool_calls("", tasks)
        } else {
            assert!(messages
                .iter()
                .any(|message| message.role == "tool" && message.content_str().contains("blue")));
            assert!(messages
                .iter()
                .any(|message| message.role == "tool" && message.content_str().contains("42")));
            AssistantMessage::new("blue and 42")
        }
    });
    let workflow = Arc::new(QuestionWorkflow {
        inputs: Mutex::new(Vec::new()),
    });
    let mut agent = LLMAgent::new(config(if explicit_input {
        "workflow-explicit"
    } else {
        "workflow-natural"
    }))
    .unwrap();
    agent.set_model(llm);
    agent.register_workflow(
        LLMWorkflowSchema {
            id: "color.workflow".into(),
            name: "choose".into(),
            version: "1.0".into(),
            description: "Ask for a color".into(),
            inputs: json!({"type":"object","properties":{"value":{"type":"integer"}}})
                .as_object()
                .unwrap()
                .clone(),
        },
        workflow.clone(),
    );
    let siblings = Arc::new(Mutex::new(0usize));
    let prefixes = Arc::new(Mutex::new(0usize));
    let count = prefixes.clone();
    agent
        .register_tool(Arc::new(LocalFunction::new(
            tool_card("prefix"),
            move |value| {
                *count.lock().unwrap() += 1;
                Ok(value)
            },
        )))
        .unwrap();
    let count = siblings.clone();
    agent
        .register_tool(Arc::new(LocalFunction::new(
            tool_card("echo"),
            move |value| {
                *count.lock().unwrap() += 1;
                Ok(value)
            },
        )))
        .unwrap();
    let mut session = create_agent_session(
        Some(if explicit_input {
            "workflow-explicit"
        } else {
            "workflow-natural"
        }),
        Some("workflow-agent"),
    );
    let interrupted = agent
        .controller_mut()
        .invoke(json!({"query":"start"}), &mut session)
        .await
        .unwrap();
    assert_eq!(interrupted.as_array().unwrap().len(), 1);
    assert_eq!(interrupted[0]["type"], "__interaction__");
    assert_eq!(interrupted[0]["payload"]["id"], "choose-color");
    assert_eq!(*prefixes.lock().unwrap(), 1);
    assert_eq!(
        *siblings.lock().unwrap(),
        0,
        "the sibling waits for workflow completion"
    );
    let resume = if explicit_input {
        json!({"query":{"user_inputs":{"choose-color":"blue"},"raw_inputs":null}})
    } else {
        json!({"query":"blue"})
    };
    let result = agent
        .controller_mut()
        .invoke(resume, &mut session)
        .await
        .unwrap();
    assert_eq!(
        result,
        json!({"output":"blue and 42","result_type":"answer"})
    );
    assert_eq!(workflow.inputs.lock().unwrap().len(), 2);
    assert_eq!(
        *prefixes.lock().unwrap(),
        1,
        "the tool completed before interruption must never replay"
    );
    assert_eq!(
        *siblings.lock().unwrap(),
        1,
        "the original remaining sibling runs once"
    );
    assert_eq!(
        seen.lock().unwrap().len(),
        if explicit_input { 2 } else { 3 }
    );
    assert!(
        session.get_state("llm_controller").unwrap()["interrupted_tasks"]
            .as_object()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn explicit_workflow_input_resumes_saved_tasks_without_replanning() {
    workflow_interruption_resumes_remaining_tasks(true).await;
}

#[tokio::test]
async fn natural_language_workflow_resume_replans_and_continues_the_saved_tasks() {
    workflow_interruption_resumes_remaining_tasks(false).await;
}

#[tokio::test]
async fn external_session_invoke_preserves_parent_frames_and_stream_lifetime() {
    let mut agent = LLMAgent::new(config("external-invoke")).unwrap();
    agent.set_model(model(|_, _, _| AssistantMessage::new("external invoke answer")).0);
    let mut session = create_agent_session(Some("external-invoke"), Some("external-agent"));
    let sender = session.stream_sender();
    let mut receiver = session.take_stream_rx().unwrap();
    sender
        .send(OutputSchema::new("parent", 0, json!({"before":true})))
        .await
        .unwrap();
    let answer = agent
        .invoke(json!({"query":"hello"}), Some(session))
        .await
        .unwrap();
    assert_eq!(answer["output"], "external invoke answer");
    let mut frames = Vec::new();
    while let Ok(frame) = receiver.try_recv() {
        frames.push(frame);
    }
    assert_eq!(frames[0].type_, "parent");
    assert!(frames.iter().any(|frame| frame.type_ == "llm_output"));
    assert!(frames.iter().any(|frame| frame.type_ == "answer"));
    assert!(!frames.iter().any(|frame| frame.type_ == "end_frame"));
    sender
        .send(OutputSchema::new("parent", 1, json!({"after":true})))
        .await
        .unwrap();
    assert_eq!(receiver.recv().await.unwrap().payload["after"], true);
}

#[tokio::test]
async fn external_session_stream_returns_final_result_and_keeps_the_parent_emitter_open() {
    let mut agent = LLMAgent::new(config("external-stream")).unwrap();
    agent.set_model(model(|_, _, _| AssistantMessage::new("external answer")).0);
    let mut session = create_agent_session(Some("external-stream"), Some("external-agent"));
    let sender = session.stream_sender();
    let mut parent_receiver = session.take_stream_rx().unwrap();
    let result: Vec<_> = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        Box::new(agent)
            .stream(json!({"query":"hello"}), Some(session))
            .collect(),
    )
    .await
    .expect("external sender must not keep the returned agent stream open");
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].type_, "answer");
    assert_eq!(result[0].payload["output"], "external answer");
    let mut parent_frames = Vec::new();
    while let Ok(frame) = parent_receiver.try_recv() {
        parent_frames.push(frame);
    }
    assert!(parent_frames
        .iter()
        .any(|frame| frame.type_ == "llm_output"));
    assert!(parent_frames.iter().any(|frame| frame.type_ == "answer"));
    assert!(!parent_frames.iter().any(|frame| frame.type_ == "end_frame"));
    sender
        .send(OutputSchema::new("parent", 0, json!({"still":"open"})))
        .await
        .unwrap();
    assert_eq!(parent_receiver.recv().await.unwrap().type_, "parent");
}

#[tokio::test]
async fn external_session_with_an_unclaimed_receiver_and_a_live_sender_does_not_hang() {
    let mut agent = LLMAgent::new(config("external-unclaimed")).unwrap();
    agent.set_model(model(|_, _, _| AssistantMessage::new("final only")).0);
    let session = create_agent_session(Some("external-unclaimed"), Some("external-agent"));
    let _sender = session.stream_sender();
    let result: Vec<_> = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        Box::new(agent)
            .stream(json!({"query":"hello"}), Some(session))
            .collect(),
    )
    .await
    .expect("an external live sender must not keep the returned agent stream open");
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].type_, "answer");
    assert_eq!(result[0].payload["output"], "final only");
}

#[cfg(feature = "store-sqlite")]
mod real_memory {
    use super::*;
    use futures::FutureExt;
    use openjiuwen_core::{
        agents::{
            rail::{AgentCallbackContext, AgentCallbackEvent},
            AgentCallback, LLMAgentMemory, LLMAgentMemoryRail, LLMController,
        },
        common::schema::Param,
        memory::{
            long_term::{LongTermMemory, RecentMessagesRequest, VariableNames},
            long_term_memory_contract::MemorySearchRequest,
        },
        store::Embedding,
    };
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };
    use tokio::{sync::Notify, time::timeout};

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

    fn memory_config(id: &str) -> LLMAgentConfig {
        let mut cfg = config(id);
        cfg.memory_scope_id = "agent_parity_scope".into();
        cfg.agent_memory_config.mem_variables = vec![Param::string("姓名", "用户姓名", false)];
        cfg.prompt_template = vec![
            json!({"role":"system","content":"variables={{sys_memory_variables}}\nlong_term={{sys_long_term_memory}}"}),
        ];
        cfg
    }

    fn residence_memory_config(id: &str) -> LLMAgentConfig {
        let mut cfg = memory_config(id);
        cfg.agent_memory_config.mem_variables =
            vec![Param::string("居住地", "用户居住地点", false)];
        cfg
    }

    fn extraction_model() -> (Model, Arc<Mutex<Vec<ModelCall>>>) {
        model(|round, _, _| {
            AssistantMessage::new(match round {
                0 => {
                    r#"{"has_key_information":true,"variables":[{"variable_key":"姓名","variable_value":"小明"}],"summary":"小明介绍自己的姓名"}"#
                }
                1 => r#"{"user_profile":[{"content":"小明的姓名是小明"}]}"#,
                _ => r#"{"has_key_information":false,"variables":[],"summary":""}"#,
            })
        })
    }

    struct GatedExtractor {
        started: Arc<Notify>,
        release: Arc<Notify>,
        finished: Arc<AtomicBool>,
    }

    #[async_trait]
    impl BaseModelClient for GatedExtractor {
        async fn invoke(
            &self,
            _: &str,
            _: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            self.started.notify_one();
            self.release.notified().await;
            self.finished.store(true, Ordering::SeqCst);
            Ok(AssistantMessage::new(
                r#"{"has_key_information":false,"variables":[],"summary":""}"#,
            ))
        }
        fn stream(
            &self,
            _: &str,
            _: &[BaseMessage],
            _: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            panic!("memory extraction uses invoke")
        }
    }

    async fn gated_agent(id: &str) -> (LLMAgent, Arc<Notify>, Arc<Notify>, Arc<AtomicBool>) {
        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let finished = Arc::new(AtomicBool::new(false));
        let extractor = Model::with_client(
            Box::new(GatedExtractor {
                started: started.clone(),
                release: release.clone(),
                finished: finished.clone(),
            }),
            ModelClientConfig::new("OpenAI", "unused", "https://unused.invalid/v1"),
            Some(ModelRequestConfig::new("extractor")),
        );
        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(":memory:", extractor, Arc::new(FixedEmbedding))
                .await
                .unwrap(),
        );
        let mut cfg = memory_config(id);
        cfg.agent_memory_config.enable_long_term_mem = false;
        let mut agent = LLMAgent::new(cfg).unwrap();
        agent
            .set_memory(engine)
            .set_model(model(|_, _, _| AssistantMessage::new("answer")).0);
        (agent, started, release, finished)
    }

    #[tokio::test]
    async fn controller_accepts_raw_and_wrapped_memory_shared_with_a_fresh_agent() {
        let (extractor, _) = extraction_model();
        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(":memory:", extractor, Arc::new(FixedEmbedding))
                .await
                .unwrap(),
        );
        let mut controller = LLMController::new(memory_config("controller-memory-writer"));
        assert!(controller.memory().is_none());
        assert!(controller.memory_rail().is_none());
        controller
            .set_memory(engine.clone())
            .set_model(model(|_, _, _| AssistantMessage::new("你好，小明。")).0);
        assert!(Arc::ptr_eq(controller.memory().unwrap().engine(), &engine));
        let mut session =
            create_agent_session(Some("controller-writer"), Some("controller-memory-writer"));
        let result = controller
            .invoke(json!({"query":"我叫小明","user_id":"alice"}), &mut session)
            .await
            .unwrap();
        assert_eq!(result["output"], "你好，小明。");
        controller.wait_for_memory().await.unwrap();

        // The preexisting adapter API still works. A fresh agent must obtain
        // the name from the shared engine, with no writer conversation history.
        let adapter = Arc::new(LLMAgentMemory::new(engine.clone()));
        let mut reader = LLMAgent::new(memory_config("controller-memory-reader")).unwrap();
        let (reader_model, seen) = model(|_, _, _| AssistantMessage::new("你叫小明。"));
        reader
            .controller_mut()
            .set_memory(adapter.clone())
            .set_model(reader_model);
        assert!(Arc::ptr_eq(reader.memory().unwrap(), &engine));
        assert!(Arc::ptr_eq(reader.controller().memory().unwrap(), &adapter));
        let result = reader
            .invoke(
                json!({"query":"我叫什么？","user_id":"alice","conversation_id":"controller-reader"}),
                None,
            )
            .await
            .unwrap();
        assert_eq!(result["output"], "你叫小明。");
        reader.wait_for_memory().await.unwrap();
        let calls = seen.lock().unwrap();
        assert_eq!(calls.len(), 1);
        let prompt = calls[0]
            .messages
            .iter()
            .find(|message| message.role == "system")
            .unwrap()
            .content_str();
        assert!(prompt.contains(r#""姓名":"小明""#));
    }

    #[tokio::test]
    async fn invoke_returns_during_extraction_and_its_memory_barrier_waits_for_completion() {
        let (mut agent, started, release, finished) = gated_agent("gated-invoke").await;
        let answer = timeout(
            Duration::from_secs(10),
            agent.invoke(
                json!({"query":"question","user_id":"alice","conversation_id":"gated-invoke"}),
                None,
            ),
        )
        .await
        .expect("invoke must return while memory extraction is blocked")
        .unwrap();
        assert_eq!(answer["output"], "answer");
        timeout(Duration::from_secs(10), started.notified())
            .await
            .unwrap();
        assert!(!finished.load(Ordering::SeqCst));
        let barrier = agent.wait_for_memory();
        tokio::pin!(barrier);
        assert!(
            barrier.as_mut().now_or_never().is_none(),
            "the explicit barrier waits for blocked extraction"
        );
        release.notify_one();
        timeout(Duration::from_secs(10), barrier)
            .await
            .unwrap()
            .unwrap();
        assert!(finished.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn cancelled_memory_barrier_retains_pending_writes_for_the_next_barrier() {
        let (mut agent, started, release, finished) = gated_agent("cancelled-barrier").await;
        agent
            .invoke(
                json!({"query":"question","user_id":"alice","conversation_id":"cancelled-barrier"}),
                None,
            )
            .await
            .unwrap();
        timeout(Duration::from_secs(10), started.notified())
            .await
            .unwrap();
        {
            let barrier = agent.wait_for_memory();
            tokio::pin!(barrier);
            assert!(barrier.as_mut().now_or_never().is_none());
            // Drop the pending future while extraction is still blocked.
        }
        assert!(!finished.load(Ordering::SeqCst));
        let barrier = agent.wait_for_memory();
        tokio::pin!(barrier);
        assert!(
            barrier.as_mut().now_or_never().is_none(),
            "a cancelled barrier must not discard the pending write handle"
        );
        release.notify_one();
        timeout(Duration::from_secs(10), barrier)
            .await
            .unwrap()
            .unwrap();
        assert!(finished.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn stream_remains_open_until_memory_extraction_finishes() {
        let (agent, started, release, finished) = gated_agent("gated-stream").await;
        let mut stream = Box::new(agent).stream(
            json!({"query":"question","user_id":"alice","conversation_id":"gated-stream"}),
            None,
        );
        timeout(Duration::from_secs(10), async {
            while let Some(chunk) = stream.next().await {
                if chunk.type_ == "answer" {
                    return;
                }
            }
            panic!("stream ended without an answer");
        })
        .await
        .unwrap();
        timeout(Duration::from_secs(10), started.notified())
            .await
            .unwrap();
        assert!(!finished.load(Ordering::SeqCst));
        assert!(
            stream.next().now_or_never().is_none(),
            "stream must remain pending while extraction is blocked"
        );
        release.notify_one();
        timeout(Duration::from_secs(10), async {
            while stream.next().await.is_some() {}
        })
        .await
        .unwrap();
        assert!(finished.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn registered_memory_rail_shares_the_engine_and_writes_each_turn_once() {
        let (extractor, extraction_calls) = extraction_model();
        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(":memory:", extractor, Arc::new(FixedEmbedding))
                .await
                .unwrap(),
        );
        let rail = LLMAgentMemoryRail::new(engine.clone());
        let mut agent = LLMAgent::new(memory_config("registered-memory-rail")).unwrap();
        agent.set_model(model(|_, _, _| AssistantMessage::new("你好，小明。")).0);
        // Exercise the generic lifecycle registration entry, rather than only
        // the LLMAgent-specific setter. It must replace direct memory handling.
        BaseAgent::register_rail(&mut agent, Box::new(rail.clone()))
            .await
            .unwrap();
        assert!(Arc::ptr_eq(agent.memory().unwrap(), &engine));
        assert!(Arc::ptr_eq(
            agent
                .memory_rail()
                .expect("registered memory rail")
                .engine(),
            rail.engine()
        ));
        assert!(Arc::ptr_eq(
            agent.controller().memory().unwrap().engine(),
            rail.engine()
        ));
        agent
            .invoke(
                json!({"query":"我叫小明","user_id":"alice","conversation_id":"registered-rail-session"}),
                None,
            )
            .await
            .unwrap();
        agent.wait_for_memory().await.unwrap();
        // The caller's clone shares the same completed task tracker.
        rail.wait_for_memory().await.unwrap();
        let messages = engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "alice",
                scope_id: "agent_parity_scope",
                session_id: "registered-rail-session",
                num: 10,
            })
            .await
            .unwrap();
        assert_eq!(
            messages.len(),
            2,
            "legacy and Rail writes must not both run"
        );
        assert_eq!(
            messages
                .iter()
                .map(|message| (message.role.as_str(), message.content_str()))
                .collect::<Vec<_>>(),
            [
                ("user", "我叫小明".to_string()),
                ("assistant", "你好，小明。".to_string())
            ]
        );
        assert_eq!(
            extraction_calls.lock().unwrap().len(),
            2,
            "one turn performs one analysis and one fragment extraction"
        );
    }

    #[tokio::test]
    async fn memory_rail_reuses_the_initial_snapshot_after_a_tool_updates_variables() {
        let (extractor, _) = model(|round, _, _| {
            AssistantMessage::new(if round == 0 {
                r#"{"has_key_information":true,"variables":[{"variable_key":"姓名","variable_value":"小明"}],"summary":"用户姓名为小明"}"#
            } else {
                r#"{"has_key_information":false,"variables":[],"summary":""}"#
            })
        });
        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(":memory:", extractor, Arc::new(FixedEmbedding))
                .await
                .unwrap(),
        );
        let mut cfg = memory_config("rail-snapshot");
        cfg.agent_memory_config.enable_long_term_mem = false;
        let mut seed = LLMAgent::new(cfg.clone()).unwrap();
        seed.set_model(model(|_, _, _| AssistantMessage::new("saved")).0);
        seed.set_memory(engine.clone());
        seed.invoke(
            json!({"query":"我叫小明","user_id":"alice","conversation_id":"rail-snapshot-seed"}),
            None,
        )
        .await
        .unwrap();
        seed.wait_for_memory().await.unwrap();

        let (llm, seen) = model(|round, messages, _| {
            let system = messages
                .iter()
                .find(|message| message.role == "system")
                .unwrap()
                .content_str();
            if round < 2 {
                assert!(system.contains(r#""姓名":"小明""#), "{system}");
                assert!(
                    !system.contains("小红"),
                    "a replan must retain its initial snapshot: {system}"
                );
            } else {
                assert!(
                    system.contains(r#""姓名":"小红""#),
                    "a new invoke must recall updated memory: {system}"
                );
                assert!(!system.contains("小明"), "{system}");
            }
            if round == 0 {
                AssistantMessage::with_tool_calls(
                    "",
                    vec![ToolCall::new(
                        "update-name-call",
                        "update_name",
                        r#"{"value":1}"#,
                    )],
                )
            } else {
                AssistantMessage::new("done")
            }
        });
        let rail = LLMAgentMemoryRail::new(engine.clone());
        let mut agent = LLMAgent::new(cfg).unwrap();
        agent.set_memory_rail(rail);
        agent.set_model(llm);
        let runtime = tokio::runtime::Handle::current();
        let tool_engine = engine.clone();
        agent
            .register_tool(Arc::new(LocalFunction::new(
                tool_card("update_name"),
                move |_| {
                    // LocalFunction runs sync handlers on the blocking pool.
                    runtime.block_on(tool_engine.update_variables(
                        &std::collections::BTreeMap::from([("姓名".into(), "小红".into())]),
                        "alice",
                        "agent_parity_scope",
                    ))?;
                    Ok(json!({"updated":true}))
                },
            )))
            .unwrap();
        agent
            .invoke(
                json!({"query":"update my name","user_id":"alice","conversation_id":"rail-snapshot-first"}),
                None,
            )
            .await
            .unwrap();
        agent.wait_for_memory().await.unwrap();
        assert_eq!(
            engine
                .get_variables(VariableNames::All, "alice", "agent_parity_scope")
                .await
                .unwrap()["姓名"]
                .as_deref(),
            Some("小红")
        );
        agent
            .invoke(
                json!({"query":"what is my name","user_id":"alice","conversation_id":"rail-snapshot-next"}),
                None,
            )
            .await
            .unwrap();
        agent.wait_for_memory().await.unwrap();
        assert_eq!(seen.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn memory_rail_propagates_recall_errors_and_reports_background_write_errors() {
        let engine = Arc::new(LongTermMemory::new());
        let expected = engine
            .get_variables(VariableNames::All, "alice", "agent_parity_scope")
            .await
            .unwrap_err();
        let (llm, seen) = model(|_, _, _| AssistantMessage::new("must not run"));
        let mut agent = LLMAgent::new(memory_config("rail-recall-error")).unwrap();
        agent.set_model(llm);
        agent.set_memory_rail(LLMAgentMemoryRail::new(engine));
        let error = agent
            .invoke(
                json!({"query":"question","user_id":"alice","conversation_id":"rail-recall-error"}),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.status(), expected.status());
        assert_eq!(error.message(), expected.message());
        assert!(
            seen.lock().unwrap().is_empty(),
            "recall must fail before the model runs"
        );
        agent.wait_for_memory().await.unwrap();

        // Semantic search errors are intentionally tolerated by the existing
        // adapter. Without configured variables, invoke succeeds, but the
        // explicit durability barrier must report the uninitialized write.
        let mut cfg = memory_config("rail-write-error");
        cfg.agent_memory_config.mem_variables.clear();
        let mut agent = LLMAgent::new(cfg).unwrap();
        agent.set_model(model(|_, _, _| AssistantMessage::new("answer succeeds")).0);
        let rail = LLMAgentMemoryRail::new(Arc::new(LongTermMemory::new()));
        agent.set_memory_rail(rail.clone());
        let answer = agent
            .invoke(
                json!({"query":"question","user_id":"alice","conversation_id":"rail-write-error"}),
                None,
            )
            .await
            .unwrap();
        assert_eq!(answer["output"], "answer succeeds");
        let error = agent.wait_for_memory().await.unwrap_err();
        assert!(!error.message().is_empty());
        // The caller clone shares the tracker and sees no duplicate job/error.
        rail.wait_for_memory().await.unwrap();
        agent.wait_for_memory().await.unwrap();
    }

    #[tokio::test]
    async fn replacing_a_memory_rail_keeps_its_pending_write_in_the_agent_barrier() {
        let (mut agent, started, release, finished) = gated_agent("replaced-memory-rail").await;
        let old_rail = LLMAgentMemoryRail::new(agent.memory().unwrap().clone());
        agent.set_memory_rail(old_rail.clone());
        agent
            .invoke(
                json!({"query":"question","user_id":"alice","conversation_id":"replaced-memory-rail"}),
                None,
            )
            .await
            .unwrap();
        timeout(Duration::from_secs(10), started.notified())
            .await
            .unwrap();
        assert!(!finished.load(Ordering::SeqCst));
        let replacement = LLMAgentMemoryRail::new(Arc::new(LongTermMemory::new()));
        agent.set_memory_rail(replacement.clone());
        assert!(Arc::ptr_eq(
            agent.memory_rail().unwrap().engine(),
            replacement.engine()
        ));
        assert!(!Arc::ptr_eq(agent.memory().unwrap(), old_rail.engine()));
        let barrier = agent.wait_for_memory();
        tokio::pin!(barrier);
        assert!(
            barrier.as_mut().now_or_never().is_none(),
            "replacing the rail must not discard the old pending write"
        );
        release.notify_one();
        timeout(Duration::from_secs(10), barrier)
            .await
            .unwrap()
            .unwrap();
        assert!(finished.load(Ordering::SeqCst));
        old_rail.wait_for_memory().await.unwrap();
    }

    #[tokio::test]
    async fn clearing_memory_disables_future_turns_and_keeps_pending_writes_waitable() {
        let (mut agent, started, release, finished) = gated_agent("clear-pending-memory").await;
        let engine = agent.memory().unwrap().clone();
        agent
            .invoke(
                json!({"query":"first question","user_id":"alice","conversation_id":"clear-memory-first"}),
                None,
            )
            .await
            .unwrap();
        timeout(Duration::from_secs(10), started.notified())
            .await
            .unwrap();
        assert!(!finished.load(Ordering::SeqCst));

        agent.clear_memory();
        assert!(agent.memory().is_none());
        assert!(agent.memory_rail().is_none());
        assert!(agent.controller().memory().is_none());
        assert!(agent.controller().memory_rail().is_none());
        assert!(!agent.config().memory_scope_id.is_empty());
        assert!(!agent.config().agent_memory_config.mem_variables.is_empty());
        let answer = timeout(
            Duration::from_secs(10),
            agent.invoke(
                json!({"query":"second question","user_id":"alice","conversation_id":"clear-memory-second"}),
                None,
            ),
        )
        .await
        .expect("a cleared agent must answer without waiting for its previous extraction")
        .unwrap();
        assert_eq!(answer["output"], "answer");
        assert!(
            timeout(Duration::from_millis(25), started.notified())
                .await
                .is_err(),
            "cleared memory must not start extraction for a later turn"
        );

        let barrier = agent.wait_for_memory();
        tokio::pin!(barrier);
        assert!(
            barrier.as_mut().now_or_never().is_none(),
            "clearing memory must preserve the previous write's durability barrier"
        );
        release.notify_one();
        timeout(Duration::from_secs(10), barrier)
            .await
            .unwrap()
            .unwrap();
        assert!(finished.load(Ordering::SeqCst));
        let stored = engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "alice",
                scope_id: "agent_parity_scope",
                session_id: "clear-memory-first",
                num: 10,
            })
            .await
            .unwrap();
        assert_eq!(
            stored
                .iter()
                .map(|message| (message.role.as_str(), message.content_str()))
                .collect::<Vec<_>>(),
            [
                ("user", "first question".to_string()),
                ("assistant", "answer".to_string())
            ]
        );
        assert!(
            engine
                .get_recent_messages(RecentMessagesRequest {
                    user_id: "alice",
                    scope_id: "agent_parity_scope",
                    session_id: "clear-memory-second",
                    num: 10,
                })
                .await
                .unwrap()
                .is_empty(),
            "a later turn must not be written to the detached memory engine"
        );
    }

    #[tokio::test]
    async fn shared_memory_rail_barrier_is_woken_and_waits_for_a_new_concurrent_write() {
        use std::sync::atomic::AtomicUsize;
        use tokio::sync::Semaphore;

        struct SharedGatedExtractor {
            next: AtomicUsize,
            started: Arc<Semaphore>,
            completed: Arc<Semaphore>,
            release: [Arc<Semaphore>; 2],
        }

        #[async_trait]
        impl BaseModelClient for SharedGatedExtractor {
            async fn invoke(
                &self,
                _: &str,
                _: &[BaseMessage],
                _: Option<&[ToolInfo]>,
            ) -> Result<AssistantMessage, BaseError> {
                let index = self.next.fetch_add(1, Ordering::SeqCst);
                self.started.add_permits(1);
                self.release[index].acquire().await.unwrap().forget();
                self.completed.add_permits(1);
                Ok(AssistantMessage::new(
                    r#"{"has_key_information":false,"variables":[],"summary":""}"#,
                ))
            }

            fn stream(
                &self,
                _: &str,
                _: &[BaseMessage],
                _: Option<&[ToolInfo]>,
            ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>
            {
                panic!("memory extraction uses invoke")
            }
        }

        let started = Arc::new(Semaphore::new(0));
        let completed = Arc::new(Semaphore::new(0));
        let release = [Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(0))];
        let extractor = Model::with_client(
            Box::new(SharedGatedExtractor {
                next: AtomicUsize::new(0),
                started: started.clone(),
                completed: completed.clone(),
                release: release.clone(),
            }),
            ModelClientConfig::new("OpenAI", "unused", "https://unused.invalid/v1"),
            Some(ModelRequestConfig::new("shared-gated-extractor")),
        );
        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(":memory:", extractor, Arc::new(FixedEmbedding))
                .await
                .unwrap(),
        );
        let rail = LLMAgentMemoryRail::new(engine.clone());
        let mut cfg = memory_config("shared-rail-first");
        cfg.agent_memory_config.enable_long_term_mem = false;
        let mut first = LLMAgent::new(cfg.clone()).unwrap();
        first.set_memory_rail(rail.clone());
        first.set_model(model(|_, _, _| AssistantMessage::new("first answer")).0);
        cfg.id = "shared-rail-second".into();
        let mut second = LLMAgent::new(cfg).unwrap();
        second.set_memory_rail(rail.clone());
        second.set_model(model(|_, _, _| AssistantMessage::new("second answer")).0);
        first
            .invoke(
                json!({"query":"first question","user_id":"alice","conversation_id":"shared-rail-first"}),
                None,
            )
            .await
            .unwrap();
        timeout(Duration::from_secs(10), started.acquire())
            .await
            .unwrap()
            .unwrap()
            .forget();

        // Use a real task waker, and explicitly observe its first poll. Polling
        // this barrier with now_or_never would install a noop waker itself and
        // could not detect schedule_write accidentally replacing that waker.
        let barrier_polled = Arc::new(Notify::new());
        let observed = barrier_polled.clone();
        let waiter_rail = rail.clone();
        let mut waiter = tokio::spawn(async move {
            let barrier = waiter_rail.wait_for_memory();
            tokio::pin!(barrier);
            let mut first_poll = true;
            futures::future::poll_fn(|cx| {
                let result = std::future::Future::poll(barrier.as_mut(), cx);
                if first_poll {
                    first_poll = false;
                    observed.notify_one();
                }
                result
            })
            .await
        });
        timeout(Duration::from_secs(10), barrier_polled.notified())
            .await
            .unwrap();
        // A different user allows both extraction jobs to run independently of
        // the engine's per-user write lock while sharing the same Rail tracker.
        second
            .invoke(
                json!({"query":"second question","user_id":"bob","conversation_id":"shared-rail-second"}),
                None,
            )
            .await
            .unwrap();
        timeout(Duration::from_secs(10), started.acquire())
            .await
            .unwrap()
            .unwrap()
            .forget();
        release[0].add_permits(1);
        timeout(Duration::from_secs(10), completed.acquire())
            .await
            .unwrap()
            .unwrap()
            .forget();
        assert!(
            timeout(Duration::from_millis(25), &mut waiter)
                .await
                .is_err(),
            "the active barrier must also wait for the second, newly scheduled write"
        );
        release[1].add_permits(1);
        timeout(Duration::from_secs(10), waiter)
            .await
            .expect("write completion must wake the shared Rail barrier")
            .unwrap()
            .unwrap();
        timeout(Duration::from_secs(10), completed.acquire())
            .await
            .unwrap()
            .unwrap()
            .forget();
        for (user, session) in [
            ("alice", "shared-rail-first"),
            ("bob", "shared-rail-second"),
        ] {
            assert_eq!(
                engine
                    .get_recent_messages(RecentMessagesRequest {
                        user_id: user,
                        scope_id: "agent_parity_scope",
                        session_id: session,
                        num: 10,
                    })
                    .await
                    .unwrap()
                    .len(),
                2
            );
        }
    }

    #[tokio::test]
    async fn disabled_memory_rail_skips_an_uninitialized_engine_even_with_a_user() {
        let mut cfg = memory_config("disabled-memory-rail");
        cfg.agent_memory_config.enable_long_term_mem = false;
        cfg.agent_memory_config.mem_variables.clear();
        let mut agent = LLMAgent::new(cfg).unwrap();
        agent.set_model(model(|_, _, _| AssistantMessage::new("memory is disabled")).0);
        let rail = LLMAgentMemoryRail::new(Arc::new(LongTermMemory::new()));
        agent.set_memory_rail(rail.clone());
        let answer = agent
            .invoke(
                json!({"query":"question","user_id":"alice","conversation_id":"disabled-memory-rail"}),
                None,
            )
            .await
            .unwrap();
        assert_eq!(answer["output"], "memory is disabled");
        agent.wait_for_memory().await.unwrap();
        rail.wait_for_memory().await.unwrap();
    }

    struct FinishInvokeCallback {
        answer: Value,
    }

    #[async_trait]
    impl AgentCallback for FinishInvokeCallback {
        async fn fire(&self, _: &AgentCallbackContext<'_>) {}

        async fn fire_mut(&self, ctx: &mut AgentCallbackContext<'_>) {
            ctx.request_force_finish(self.answer.clone());
        }
    }

    async fn force_finished_answer_is_written(event: AgentCallbackEvent, priority: i32) {
        let id = format!("force-finish-{event:?}-{priority}");
        let (extractor, extraction_calls) = model(|_, _, _| {
            AssistantMessage::new(r#"{"has_key_information":false,"variables":[],"summary":""}"#)
        });
        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(":memory:", extractor, Arc::new(FixedEmbedding))
                .await
                .unwrap(),
        );
        let mut cfg = memory_config(&id);
        cfg.agent_memory_config.enable_long_term_mem = false;
        let mut agent = LLMAgent::new(cfg).unwrap();
        agent.set_memory_rail(LLMAgentMemoryRail::new(engine.clone()));
        let (llm, model_calls) = model(|_, _, _| AssistantMessage::new("original model answer"));
        agent.set_model(llm);
        let final_result = json!({"output":"final callback answer","result_type":"answer"});
        agent.register_callback(
            event,
            Arc::new(FinishInvokeCallback {
                answer: final_result.clone(),
            }),
            priority,
        );
        let output = agent
            .invoke(
                json!({"query":"question for callback","user_id":"alice","conversation_id":id}),
                None,
            )
            .await
            .unwrap();
        assert_eq!(output, final_result);
        agent.wait_for_memory().await.unwrap();
        let messages = engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "alice",
                scope_id: "agent_parity_scope",
                session_id: &id,
                num: 10,
            })
            .await
            .unwrap();
        assert_eq!(
            messages
                .iter()
                .map(|message| (message.role.as_str(), message.content_str()))
                .collect::<Vec<_>>(),
            [
                ("user", "question for callback".to_string()),
                ("assistant", "final callback answer".to_string())
            ],
            "memory must store exactly the final outward result at {event:?} priority {priority}"
        );
        assert_eq!(extraction_calls.lock().unwrap().len(), 1);
        assert_eq!(
            model_calls.lock().unwrap().len(),
            usize::from(event == AgentCallbackEvent::AfterInvoke)
        );
    }

    #[tokio::test]
    async fn before_invoke_force_finish_writes_the_final_answer_once() {
        for priority in [100, 0] {
            force_finished_answer_is_written(AgentCallbackEvent::BeforeInvoke, priority).await;
        }
    }

    #[tokio::test]
    async fn after_invoke_force_finish_writes_the_final_answer_once() {
        // Both sides of the memory rail's priority must persist the outward
        // replacement, rather than racing to write the original model result.
        for priority in [100, 0] {
            force_finished_answer_is_written(AgentCallbackEvent::AfterInvoke, priority).await;
        }
    }

    #[tokio::test]
    async fn missing_user_skips_recall_and_write_even_with_an_uninitialized_memory_engine() {
        let mut agent = LLMAgent::new(memory_config("no-user")).unwrap();
        agent.set_model(model(|_, _, _| AssistantMessage::new("anonymous answer")).0);
        agent.set_memory(Arc::new(LongTermMemory::new()));
        let result = agent
            .invoke(
                json!({"query":"anonymous","conversation_id":"no-user"}),
                None,
            )
            .await
            .unwrap();
        assert_eq!(result["output"], "anonymous answer");
        agent.wait_for_memory().await.unwrap();
    }

    #[tokio::test]
    async fn actual_long_term_memory_survives_sessions_respects_users_and_uses_the_explicit_session(
    ) {
        let (extractor, extraction_calls) = extraction_model();
        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(":memory:", extractor, Arc::new(FixedEmbedding))
                .await
                .unwrap(),
        );
        let (llm, seen) = model(|_, _, _| AssistantMessage::new("你好，小明。"));
        let mut agent = LLMAgent::new(memory_config("memory-writer")).unwrap();
        agent.set_model(llm);
        agent.set_memory(engine.clone());
        assert!(Arc::ptr_eq(
            agent.memory().unwrap(),
            agent.controller().memory().unwrap().engine()
        ));
        agent.invoke(
            json!({"query":"我叫小明","user_id":"alice","conversation_id":"untrusted-input-session"}),
            Some(create_agent_session(Some("explicit-memory-session"), Some("memory-writer"))),
        ).await.unwrap();
        agent.wait_for_memory().await.unwrap();
        let variables = engine
            .get_variables(VariableNames::All, "alice", "agent_parity_scope")
            .await
            .unwrap();
        assert_eq!(variables["姓名"].as_deref(), Some("小明"));
        let messages = engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "alice",
                scope_id: "agent_parity_scope",
                session_id: "explicit-memory-session",
                num: 10,
            })
            .await
            .unwrap();
        assert_eq!(
            messages
                .iter()
                .map(|message| (message.role.as_str(), message.content_str()))
                .collect::<Vec<_>>(),
            [
                ("user", "我叫小明".to_string()),
                ("assistant", "你好，小明。".to_string())
            ]
        );
        assert!(engine
            .get_recent_messages(RecentMessagesRequest {
                user_id: "alice",
                scope_id: "agent_parity_scope",
                session_id: "untrusted-input-session",
                num: 10,
            })
            .await
            .unwrap()
            .is_empty());
        assert!(!engine
            .search_user_mem(MemorySearchRequest {
                query: "姓名",
                num: 10,
                user_id: "alice",
                scope_id: "agent_parity_scope",
                threshold: 0.3,
            })
            .await
            .unwrap()
            .is_empty());

        // A fresh agent and a different conversation share only long-term
        // memory; no conversation history can supply the saved name.
        let (reader_model, reader_seen) = model(|_, _, _| AssistantMessage::new("recalled"));
        let mut reader = LLMAgent::new(memory_config("memory-reader")).unwrap();
        reader.set_model(reader_model);
        reader.set_memory(engine.clone());
        reader.invoke(json!({"query":"我叫什么？","user_id":"alice","conversation_id":"fresh-conversation"}),None).await.unwrap();
        reader.wait_for_memory().await.unwrap();
        reader
            .invoke(
                json!({"query":"我叫什么？","user_id":"bob","conversation_id":"bob-conversation"}),
                None,
            )
            .await
            .unwrap();
        reader.wait_for_memory().await.unwrap();
        let generated_before_anonymous = extraction_calls.lock().unwrap().len();
        reader
            .invoke(
                json!({"query":"anonymous question","conversation_id":"anonymous-conversation"}),
                None,
            )
            .await
            .unwrap();
        reader.wait_for_memory().await.unwrap();
        assert_eq!(
            extraction_calls.lock().unwrap().len(),
            generated_before_anonymous,
            "missing user skips writes"
        );
        let calls = reader_seen.lock().unwrap();
        let recalled = calls[0]
            .messages
            .iter()
            .find(|message| message.role == "system")
            .unwrap()
            .content_str();
        assert!(recalled.contains(r#""姓名":"小明""#));
        assert!(recalled.contains("用户画像记忆："));
        assert!(recalled.contains("小明的姓名是小明"));
        assert!(recalled.contains("摘要记忆："));
        for call in &calls[1..] {
            assert!(
                !call
                    .messages
                    .iter()
                    .any(|message| message.role == "system"
                        && message.content_str().contains("小明")),
                "other users cannot recall alice's memory"
            );
        }
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn semantic_residence_memory_is_recalled_after_sqlite_reopen_and_is_user_scoped() {
        let path = std::env::temp_dir().join(format!(
            "llm-agent-residence-{}.sqlite",
            uuid::Uuid::new_v4()
        ));
        let (extractor, _) = model(|round, _, _| {
            AssistantMessage::new(match round {
                0 => {
                    r#"{"has_key_information":true,"variables":[{"variable_key":"居住地","variable_value":"上海陆家嘴"}],"summary":"用户家在上海陆家嘴"}"#
                }
                1 => r#"{"user_profile":[{"content":"用户家住在上海陆家嘴"}]}"#,
                _ => r#"{"has_key_information":false,"variables":[],"summary":""}"#,
            })
        });
        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(
                path.to_str().unwrap(),
                extractor,
                Arc::new(FixedEmbedding),
            )
            .await
            .unwrap(),
        );
        let (writer_model, _) = model(|_, _, _| AssistantMessage::new("我记住了。"));
        let mut writer = LLMAgent::new(residence_memory_config("residence-writer")).unwrap();
        writer.set_model(writer_model);
        writer.set_memory(engine.clone());
        writer
            .invoke(
                json!({"query":"我家在上海陆家嘴","user_id":"alice","conversation_id":"residence-write"}),
                None,
            )
            .await
            .unwrap();
        writer.wait_for_memory().await.unwrap();
        assert_eq!(
            engine
                .get_variables(VariableNames::All, "alice", "agent_parity_scope")
                .await
                .unwrap()["居住地"]
                .as_deref(),
            Some("上海陆家嘴")
        );
        drop(writer);
        drop(engine);

        let (extractor, _) = model(|_, _, _| {
            AssistantMessage::new(r#"{"has_key_information":false,"variables":[],"summary":""}"#)
        });
        let reopened = Arc::new(
            LongTermMemory::with_sqlite_store(
                path.to_str().unwrap(),
                extractor,
                Arc::new(FixedEmbedding),
            )
            .await
            .unwrap(),
        );
        let (reader_model, reader_seen) = model(|_, _, _| AssistantMessage::new("上海天气信息"));
        let mut reader = LLMAgent::new(residence_memory_config("residence-reader")).unwrap();
        reader.set_model(reader_model);
        reader.set_memory(reopened.clone());
        reader
            .invoke(
                json!({"query":"我家那的天气怎么样","user_id":"alice","conversation_id":"residence-read"}),
                None,
            )
            .await
            .unwrap();
        reader.wait_for_memory().await.unwrap();
        reader
            .invoke(
                json!({"query":"我家那的天气怎么样","user_id":"bob","conversation_id":"residence-other-user"}),
                None,
            )
            .await
            .unwrap();
        reader.wait_for_memory().await.unwrap();

        let calls = reader_seen.lock().unwrap();
        let alice_system = calls[0]
            .messages
            .iter()
            .find(|message| message.role == "system")
            .unwrap()
            .content_str();
        assert!(alice_system.contains("上海陆家嘴"), "{alice_system}");
        assert!(
            alice_system.contains("用户家住在上海陆家嘴"),
            "{alice_system}"
        );
        let bob_system = calls[1]
            .messages
            .iter()
            .find(|message| message.role == "system")
            .unwrap()
            .content_str();
        assert!(
            !bob_system.contains("上海陆家嘴"),
            "another user must not receive Alice's residence: {bob_system}"
        );
        drop(calls);
        drop(reader);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn streaming_finishes_only_after_memory_is_persisted_and_sqlite_can_be_reopened() {
        let path =
            std::env::temp_dir().join(format!("llm-agent-parity-{}.sqlite", uuid::Uuid::new_v4()));
        let (extractor, _) = extraction_model();
        let engine = Arc::new(
            LongTermMemory::with_sqlite_store(
                path.to_str().unwrap(),
                extractor,
                Arc::new(FixedEmbedding),
            )
            .await
            .unwrap(),
        );
        let (llm, _) = model(|_, _, _| AssistantMessage::new("你好，小明。"));
        let mut agent = LLMAgent::new(memory_config("durable-stream")).unwrap();
        agent.set_model(llm);
        agent.set_memory(engine.clone());
        let chunks: Vec<_> = Box::new(agent)
            .stream(
                json!({"query":"我叫小明","user_id":"alice","conversation_id":"durable-session"}),
                None,
            )
            .collect()
            .await;
        assert!(chunks.iter().any(|chunk| chunk.type_ == "answer"));
        assert_eq!(
            engine
                .get_variables(VariableNames::All, "alice", "agent_parity_scope")
                .await
                .unwrap()["姓名"]
                .as_deref(),
            Some("小明")
        );
        drop(engine);
        let (extractor, _) = extraction_model();
        let reopened = LongTermMemory::with_sqlite_store(
            path.to_str().unwrap(),
            extractor,
            Arc::new(FixedEmbedding),
        )
        .await
        .unwrap();
        assert_eq!(
            reopened
                .get_variables(VariableNames::All, "alice", "agent_parity_scope")
                .await
                .unwrap()["姓名"]
                .as_deref(),
            Some("小明")
        );
        assert_eq!(
            reopened
                .get_recent_messages(RecentMessagesRequest {
                    user_id: "alice",
                    scope_id: "agent_parity_scope",
                    session_id: "durable-session",
                    num: 10,
                })
                .await
                .unwrap()
                .len(),
            2
        );
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }
}

/// Run explicitly with DEEPSEEK_API_KEY set. Credentials are read only at run
/// time and are never included in assertions, output, or persisted fixtures.
#[tokio::test]
#[ignore = "uses a live DeepSeek API; set DEEPSEEK_API_KEY and run with --ignored"]
async fn live_deepseek_executes_a_tool_and_streams_its_answer() {
    let api_key =
        std::env::var("DEEPSEEK_API_KEY").expect("DEEPSEEK_API_KEY must be set for the live test");
    let api_base =
        std::env::var("DEEPSEEK_API_BASE").unwrap_or_else(|_| "https://api.deepseek.com".into());
    let model_name = std::env::var("DEEPSEEK_MODEL").unwrap_or_else(|_| "deepseek-chat".into());
    let mut cfg = config("deepseek-parity");
    cfg.model_client_config =
        Some(ModelClientConfig::new("DeepSeek", &api_key, &api_base).with_verify_ssl(true));
    let mut request = ModelRequestConfig::new(&model_name);
    request.temperature = 0.0;
    request.max_tokens = Some(256);
    cfg.model_request_config = Some(request);
    cfg.prompt_template = vec![
        json!({"role":"system","content":"You must call the echo tool with value 42 before answering. After the tool returns, answer exactly VERIFIED_42."}),
    ];
    let executions = Arc::new(Mutex::new(0usize));
    let count = executions.clone();
    let mut agent = LLMAgent::new(cfg).unwrap();
    agent
        .register_tool(Arc::new(LocalFunction::new(
            tool_card("echo"),
            move |value| {
                *count.lock().unwrap() += 1;
                Ok(value)
            },
        )))
        .unwrap();
    let chunks: Vec<_> = Box::new(agent)
        .stream(
            json!({"query":"Verify 42 using the tool.","conversation_id":"deepseek-live"}),
            None,
        )
        .collect()
        .await;
    assert!(
        *executions.lock().unwrap() > 0,
        "the live model must execute the registered tool"
    );
    assert!(chunks.iter().any(|chunk| chunk.type_ == "llm_output"));
    assert!(chunks.iter().any(|chunk| {
        chunk.type_ == "answer"
            && chunk.payload["output"]
                .as_str()
                .is_some_and(|answer| answer.contains("VERIFIED_42"))
    }));
}
