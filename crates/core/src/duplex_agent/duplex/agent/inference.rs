//! 端侧文本模型和音频 FC 共享提交、输出和工具续轮协议。
use super::*;
use crate::agent_base::rail::{step_shortcut, AgentCallbackEvent as Event};
use crate::models::{chunk::AssistantMessageChunk, message::AssistantMessage};
use crate::tools::tool_info::ToolInfo;

impl Model for Ports {
    fn generate(&self, input: RoundInput, sink: FrameSink) -> Handle {
        let turn = self.turn(&input.view);
        let client = self.client.clone();
        let name = self.config.react.model_name.clone();
        let streaming = self.config.streaming;
        Handle::spawn(move |token| async move {
            let turn = match turn {
                Ok(t) => t,
                Err(e) => {
                    sink.fail(e.to_string(), false);
                    return;
                }
            };
            let mut sequence = 0;
            let work = async {
                let response = if let Some(voice) = turn.voice.as_ref() {
                    if input.view.source != "T" {
                        return Err(build_error(
                            StatusCode::Error,
                            "missing accepted voice decision",
                        ));
                    }
                    let history = &input.view.history;
                    let batch = context::voice_messages(&input.input, history);
                    if batch.is_empty() {
                        return Ok(Answer {
                            silent: true,
                            ..Default::default()
                        });
                    }
                    let (prior, current) = context::voice_context(history, turn.id());
                    voice::propose_voice_round(voice, &batch, &prior, &current, input.tools_allowed)
                        .await?
                } else {
                    let messages = context::messages(&input, &turn.state.prompts.build());
                    let tools = if input.tools_allowed {
                        turn.cards
                            .values()
                            .map(ToolCard::tool_info)
                            .collect::<Vec<_>>()
                    } else {
                        Vec::new()
                    };
                    let mut round = ModelRound {
                        client: &client,
                        name: &name,
                        streaming,
                        sink: &sink,
                        sequence: &mut sequence,
                    };
                    round.run(turn.hooks.as_deref(), messages, tools).await?
                };
                Ok::<_, BaseError>(Answer {
                    text: text(&response.content),
                    calls: plan(response.tool_calls.unwrap_or_default()),
                    ..Default::default()
                })
            };
            let result = tokio::select! {
                biased;
                _=token.cancelled()=>return,
                result=AssertUnwindSafe(work).catch_unwind()=>result,
            };
            match result {
                Ok(Ok(answer)) => {
                    sink.accept(Frame {
                        seq: sequence + 1,
                        final_answer: Some(answer),
                        ..Default::default()
                    });
                }
                Ok(Err(e)) => {
                    sink.fail(e.to_string(), false);
                }
                Err(_) => {
                    sink.fail("model callback failed", false);
                }
            }
        })
    }
}

struct ModelRound<'a> {
    client: &'a Client,
    name: &'a str,
    streaming: bool,
    sink: &'a FrameSink,
    sequence: &'a mut u64,
}

impl ModelRound<'_> {
    async fn run(
        &mut self,
        hooks: Option<&base::Invocation>,
        messages: Vec<BaseMessage>,
        tools: Vec<ToolInfo>,
    ) -> Result<AssistantMessage, BaseError> {
        let tools = (!tools.is_empty()).then_some(tools);
        let Some(hooks) = hooks.filter(|h| {
            h.observes(&[
                Event::BeforeModelCall,
                Event::AfterModelCall,
                Event::OnModelException,
            ])
        }) else {
            return self.call(&messages, tools.as_deref()).await;
        };
        let mut ctx = hooks.context(json!({
            "messages": messages, "tools": tools, "model_context": null, "response": null,
        }));
        ctx.extra.remove("llm.skipped_by_rail");
        hooks.fire(Event::BeforeModelCall, &mut ctx).await?;
        let response = if let Some(finish) = ctx.consume_force_finish() {
            let output = finish.result.get("output").unwrap_or(&finish.result);
            AssistantMessage::new(&text(output))
        } else if let Some(supplied) = step_shortcut::supplied_model_response(&ctx)? {
            ctx.extra.insert("llm.skipped_by_rail".into(), json!(true));
            supplied
        } else {
            let messages: Vec<BaseMessage> =
                serde_json::from_value(ctx.inputs["messages"].clone()).map_err(controller_error)?;
            let tools: Option<Vec<ToolInfo>> =
                serde_json::from_value(ctx.inputs["tools"].clone()).map_err(controller_error)?;
            match self.call(&messages, tools.as_deref()).await {
                Ok(response) => response,
                Err(error) => {
                    ctx.exception = Some(error.to_string());
                    hooks.fire(Event::OnModelException, &mut ctx).await?;
                    step_shortcut::supplied_model_response(&ctx)?.ok_or(error)?
                }
            }
        };
        let fields = ctx
            .inputs
            .as_object_mut()
            .ok_or_else(|| controller_error("expected object in model callback inputs"))?;
        fields.insert("response".into(), json!(response));
        hooks.fire(Event::AfterModelCall, &mut ctx).await?;
        Ok(step_shortcut::supplied_model_response(&ctx)?.unwrap_or(response))
    }

    async fn call(
        &mut self,
        messages: &[BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Result<AssistantMessage, BaseError> {
        if !self.streaming {
            return self.client.invoke(self.name, messages, tools).await;
        }
        use futures::StreamExt;
        let mut stream = self.client.stream(self.name, messages, tools);
        let mut merged = AssistantMessageChunk::empty();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            *self.sequence += 1;
            merged.add(&chunk);
            self.sink.accept(Frame {
                seq: *self.sequence,
                text_delta: chunk.content.unwrap_or_default(),
                has_tool_delta: chunk.tool_calls.is_some_and(|c| !c.is_empty()),
                final_answer: None,
            });
        }
        Ok(AssistantMessage {
            content: Value::String(merged.content.unwrap_or_default()),
            tool_calls: merged.tool_calls,
            ..AssistantMessage::new("")
        })
    }
}

#[async_trait]
impl Output for Ports {
    async fn send(&self, view: &View, seq: u64, delta: String) -> PortResult<Receipt> {
        let turn = self.turn(view)?;
        if !turn.cancelled.is_cancelled() {
            if let Some(output) = &turn.output {
                let index = turn.seq.fetch_add(1, Ordering::AcqRel);
                let frame = OutputSchema::new(
                    "llm_output",
                    index,
                    json!({"content":delta,"result_type":"answer"}),
                );
                output
                    .send(StreamFrame::Raw(frame))
                    .await
                    .map_err(|_| PortError::invalid("turn stream closed"))?;
            } else {
                let mut text = lock(&turn.text);
                if seq == 1 && turn.observer.is_some() {
                    text.clear();
                }
                text.push_str(&delta);
            }
        }
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
    async fn seal(&self, view: &View, cursor: u64, completion: &str) -> PortResult<Receipt> {
        let turn = self.turn(view)?;
        if completion == "INTERRUPTED" {
            turn.cancelled.cancel();
        }
        if view
            .environment
            .get("committedToolCount")
            .is_some_and(|n| n != "0")
        {
            // 流式消费者已收到中间文本，同步调用只返回工具处理后的最终答复。
            lock(&turn.text).clear();
        } else if view.source == "T"
            && cursor > 0
            && completion == "COMPLETE"
            && !turn.cancelled.is_cancelled()
        {
            // 工具轮可以分多次收口。每段只交付一次，不等同一输入的其他工具全部结束。
            if let Some(observer) = &turn.observer {
                observer.on_sealed(&turn.session_id, &turn.host_turn_id, &lock(&turn.text));
            }
        }
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
}
