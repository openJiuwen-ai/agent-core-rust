//! 端侧文本模型和音频 FC 共享提交、输出和工具续轮协议。
use super::*;
use crate::models::{chunk::AssistantMessageChunk, message::AssistantMessage};

impl Model for Ports {
    fn generate(&self, input: RoundInput, sink: FrameSink) -> Handle {
        let turn = self.turn(&input.view);
        let client = self.client.clone();
        let messages = context::messages(
            &input,
            &self.config.prompt,
            turn.as_ref().is_ok_and(|t| t.voice.is_some()),
        );
        let tools = if input.tools_allowed {
            lock(&self.tools)
                .values()
                .map(ToolCard::tool_info)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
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
                if input.view.source == "T"
                    && turn.voice.as_ref().is_some_and(|v| v.answer_handed_off())
                {
                    return Ok(Answer {
                        silent: true,
                        ..Default::default()
                    });
                }
                let tools = (!tools.is_empty()).then_some(tools.as_slice());
                let response = if let Some(voice) = turn.voice.as_ref() {
                    voice::propose_voice_round(voice, &messages).await?
                } else if streaming {
                    use futures::StreamExt;
                    let mut stream = client.stream(&name, &messages, tools);
                    let mut merged = AssistantMessageChunk::empty();
                    while let Some(chunk) = stream.next().await {
                        let chunk = chunk?;
                        sequence += 1;
                        merged.add(&chunk);
                        sink.accept(Frame {
                            seq: sequence,
                            text_delta: chunk.content.unwrap_or_default(),
                            has_tool_delta: chunk.tool_calls.is_some_and(|c| !c.is_empty()),
                            final_answer: None,
                        });
                    }
                    AssistantMessage {
                        content: Value::String(merged.content.unwrap_or_default()),
                        tool_calls: merged.tool_calls,
                        ..AssistantMessage::new("")
                    }
                } else {
                    client.invoke(&name, &messages, tools).await?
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

#[async_trait]
impl Output for Ports {
    async fn send(&self, view: &View, _seq: u64, delta: String) -> PortResult<Receipt> {
        let turn = self.turn(view)?;
        if !turn.cancelled.load(Ordering::Acquire) {
            if turn.stream {
                let index = turn.seq.fetch_add(1, Ordering::AcqRel);
                let frame = OutputSchema::new(
                    "llm_output",
                    index,
                    json!({"content":delta,"result_type":"answer"}),
                );
                turn.output
                    .send(StreamFrame::Raw(frame))
                    .await
                    .map_err(|_| PortError::invalid("turn stream closed"))?;
            } else {
                if !delta.trim().is_empty() {
                    turn.tool_answer
                        .store(view.source == "T", Ordering::Release);
                }
                lock(&turn.text).push_str(&delta);
            }
        }
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
    async fn seal(&self, view: &View, _cursor: u64, completion: &str) -> PortResult<Receipt> {
        let turn = self.turn(view)?;
        if completion == "INTERRUPTED" {
            turn.cancelled.store(true, Ordering::Release);
        }
        if view
            .environment
            .get("committedToolCount")
            .is_some_and(|n| n != "0")
        {
            // 流式消费者已收到中间文本，同步调用只返回工具处理后的最终答复。
            lock(&turn.text).clear();
        }
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
}
