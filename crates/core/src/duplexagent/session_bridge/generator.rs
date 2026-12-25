//! 模型增量只提交给会话循环，匹配器与模型的胜负由同一处裁决。
use super::*;
use crate::duplexagent::base::remote_tool_stream_tracker::RemoteToolStreamTracker;
use crate::models::chunk::AssistantMessageChunk;

pub(in crate::duplexagent) struct Delivery<'a> {
    sink: &'a FrameSink,
    sequence: u64,
    pub(in crate::duplexagent) voice: Option<&'a VoiceTurnContext>,
}

impl Delivery<'_> {
    pub(in crate::duplexagent) fn push(&mut self, chunk: &AssistantMessageChunk) {
        self.sequence += 1;
        self.sink.accept(Frame {
            seq: self.sequence,
            text_delta: chunk.content.clone().unwrap_or_default(),
            has_tool_delta: chunk
                .tool_calls
                .as_ref()
                .is_some_and(|calls| !calls.is_empty()),
            final_answer: None,
        });
    }
}

impl Model for Ports {
    fn generate(&self, input: RoundInput, sink: FrameSink) -> Handle {
        let resources = self
            .owner()
            .and_then(|owner| self.turn(&input.view).map(|turn| (owner, turn)));
        Handle::spawn(move |token| async move {
            let (owner, turn) = match resources {
                Ok(pair) => pair,
                Err(e) => {
                    sink.fail(e.to_string(), false);
                    return;
                }
            };
            let mut delivery = Delivery {
                sink: &sink,
                sequence: 0,
                voice: turn.voice.as_deref(),
            };
            let work = turn.scoped(generate(&owner, &turn, &input, &mut delivery));
            let result = tokio::select! {
                biased;
                _ = token.cancelled() => return,
                result = AssertUnwindSafe(work).catch_unwind() => result,
            };
            match result {
                Ok(Ok(answer)) => {
                    sink.accept(Frame {
                        seq: delivery.sequence + 1,
                        final_answer: Some(answer),
                        ..Default::default()
                    });
                }
                Ok(Err(reason)) => {
                    sink.fail(reason, false);
                }
                Err(_) => {
                    sink.fail("model callback failed", false);
                }
            }
        })
    }
}

async fn generate(
    owner: &DuplexReActAgent,
    turn: &Turn,
    input: &RoundInput,
    delivery: &mut Delivery<'_>,
) -> Result<Answer, String> {
    // 已交接的工具回执仍由会话提交。合并窗口把结果交给新轮次，旧轮次无需再次汇总。
    if input.view.source == "T" && turn.voice.as_ref().is_some_and(|v| v.answer_handed_off()) {
        return Ok(Answer {
            silent: true,
            ..Default::default()
        });
    }
    let mut window = context::window(owner, turn, input)
        .await
        .map_err(|e| e.to_string())?;
    let original = window.clone();
    let mut callback = turn.context(owner, &original);
    let iteration = (turn.iteration.fetch_add(1, Ordering::AcqRel) + 1) as i32;
    model::stamp_model_call_iteration(&mut callback, iteration);
    let config = owner.runtime_config();
    let tools = if input.tools_allowed {
        owner
            .react_loop()
            .resolve_tools_for_round(&owner.duplex_ability_manager().list_tool_info())
    } else {
        Vec::new()
    };
    let response = model::railed_call_model(
        owner.react_loop().model(),
        config,
        Some(owner),
        &mut callback,
        &mut window,
        &tools,
        config.react_config(),
        Some(turn.host.get_inner()),
        turn.emitter.as_deref(),
        &mut RemoteToolStreamTracker::new(),
        None,
        &[],
        iteration,
        false,
        model::DeliveryMode::Session(delivery),
    )
    .await?;
    if let Some(forced) = finish::try_consume_force_finish(&mut callback) {
        let text = ports::answer_text(&forced);
        lock(&turn.outcome).forced = Some(forced);
        return Ok(Answer {
            text,
            ..Default::default()
        });
    }
    let response = response.ok_or("model returned no answer")?;
    Ok(Answer {
        text: text(&response.content),
        calls: plan(response.tool_calls.unwrap_or_default()),
        ..Default::default()
    })
}
