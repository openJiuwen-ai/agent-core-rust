//! 把宿主注册的回调、匹配器、工具和流接入同一个会话循环。
use super::*;
use crate::duplexagent::stream::agent_stream_event::AgentStreamEvent;

pub(super) fn answer_text(value: &Value) -> String {
    text(
        value
            .get("output")
            .or_else(|| value.get("answer"))
            .unwrap_or(value),
    )
}

#[async_trait]
impl Hooks for Ports {
    async fn before_round(&self, view: View, _budget: Duration, live: Live) -> PortResult<View> {
        if view.source == "U" && live.active() {
            let turn = self.turn(&view)?;
            if turn.candidate.get().is_some() {
                return Ok(view);
            }
            let owner = self.owner()?;
            let ctx = context::current(&owner, &turn).await?;
            let forced = turn
                .scoped(async {
                    let mut callback = turn.context(&owner, &ctx);
                    ReactLoop::fire_before_invoke(
                        Some(owner.as_ref()),
                        &mut callback,
                        &turn.query,
                        Some(&turn.inputs),
                    )
                    .await
                })
                .await;
            if live.active() {
                lock(&turn.outcome).forced = forced;
            }
        }
        Ok(view)
    }

    async fn after_round(
        &self,
        input: RoundInput,
        answer: Answer,
        completion: Completion,
        _live: Live,
    ) -> PortResult<Answer> {
        if !context::is_candidate(&input.view.scope) || completion.kind != "COMPLETE" {
            return Ok(answer);
        }
        // 只保留已胜出的候选，正式会话提交之前不可播报、执行工具或修改共享历史。
        self.turn(&input.view)?
            .candidate
            .set(answer)
            .map_err(|_| PortError::invalid("duplicate voice decision"))?;
        Ok(Answer {
            silent: true,
            ..Default::default()
        })
    }
}

pub(super) struct Registered {
    pub(super) ports: Arc<Ports>,
    pub(super) parallel: bool,
}

fn hit(answer: Answer) -> Match {
    Match::Hit {
        answer,
        covered_ids: HashSet::new(),
    }
}

#[async_trait]
impl Matcher for Registered {
    async fn match_input(&self, input: RoundInput) -> PortResult<Match> {
        if input.view.source != "U" {
            return Ok(Match::Miss);
        }
        let turn = self.ports.turn(&input.view)?;
        if let Some(answer) = turn.candidate.get() {
            return Ok(hit(answer.clone()));
        }
        if let Some(forced) = &lock(&turn.outcome).forced {
            return Ok(hit(Answer {
                text: answer_text(forced),
                ..Default::default()
            }));
        }
        let owner = self.ports.owner()?;
        let config = owner.controller().config();
        if self.parallel != config.enable_parallel_coordination() {
            return Ok(Match::Miss);
        }
        let matchers = owner.controller().matcher_registry().get_matchers();
        if matchers.is_empty() {
            return Ok(Match::Miss);
        }
        let mut ctx = MatchContext::new(turn.host.inner_arc());
        let mut window = context::window(&owner, &turn, &input).await?;
        let mut messages = window.get_messages().to_vec();
        // 当前输入单独传给匹配器，避免会话原子性模式重复拼接。
        messages.truncate(messages.len().saturating_sub(input.input.len()));
        window.set_messages(messages.clone());
        ctx.set_history_messages(messages);
        ctx.set_model_context(window);
        ctx.configure_session_ua_atomicity(config.enable_session_ua_atomicity);
        ctx.put_extra("inputs", turn.inputs.clone());
        let query = ctx
            .resolve_match_query(Some(&turn.query))
            .unwrap_or_else(|| turn.query.clone());
        tokio::task::spawn_blocking(move || {
            for matcher in matchers {
                let result = matcher.match_query(&query, &ctx);
                if !result.matched() {
                    continue;
                }
                let calls = matcher.build_tool_calls(&result, &ctx, &turn.task);
                let message = matcher.build_assistant_message(&calls, &result);
                let calls = plan(message.tool_calls.unwrap_or(calls));
                let text = result
                    .preset_answer()
                    .map(answer_text)
                    .unwrap_or_else(|| text(&message.content));
                if !calls.is_empty() || !text.is_empty() {
                    return hit(Answer {
                        text,
                        calls,
                        ..Default::default()
                    });
                }
            }
            Match::Miss
        })
        .await
        .map_err(|_| PortError::invalid("matcher callback failed"))
    }
}

#[async_trait]
impl Output for Ports {
    async fn send(&self, view: &View, _seq: u64, delta: String) -> PortResult<Receipt> {
        let turn = self.turn(view)?;
        if !turn.cancelled.load(Ordering::Acquire) {
            lock(&turn.outcome).text.push_str(&delta);
            let index = turn.seq.load(Ordering::Acquire);
            if let Some(emitter) = &turn.emitter {
                emitter.text_delta_with_seq(
                    &delta,
                    Some(index as i64),
                    Some(AgentStreamEvent::APPLY_DELTA),
                );
            }
            if support::has_output_stream(turn.host.get_inner()) {
                turn.write(OutputSchema::new(
                    "llm_output",
                    index,
                    json!({"content":delta,"result_type":"answer"}),
                ))
                .await
                .map_err(|e| PortError::invalid(e.message()))?;
                turn.seq.fetch_add(1, Ordering::AcqRel);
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
            lock(&turn.outcome).text.clear();
        }
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
}

#[async_trait]
impl Tools for Ports {
    async fn refresh(&self, _tenant: &str, _source: &str) -> PortResult<HashMap<String, Policy>> {
        Ok(self
            .owner()?
            .duplex_ability_manager()
            .list_tool_info()
            .into_iter()
            .map(|tool| (tool.name, Policy::default()))
            .collect())
    }
    fn execute(&self, execution: Execution, bound: BoundCall) -> Handle {
        let turn = lock(&self.active)
            .groups
            .get(&execution.group_id)
            .and_then(Weak::upgrade);
        let owner = self.owner();
        Handle::spawn(move |token| async move {
            let (Ok(owner), Some(turn)) = (owner, turn) else {
                bound.report(Report::new(
                    ReportKind::Failed,
                    "released",
                    r#"{"error":"turn released"}"#,
                ));
                return;
            };
            // 旧接口的串行选项仅约束同一输入，不应占用整个智能体的唯一执行槽。
            let _serial = match &turn.serial_tools {
                Some(gate) => Some(tokio::select! {
                    biased;
                    _ = token.cancelled() => return,
                    guard = gate.lock() => guard,
                }),
                None => None,
            };
            if turn.cancelled.load(Ordering::Acquire) || token.is_cancelled() {
                return;
            }
            if let (Some(voice), Some(calls)) = (&turn.voice, turn.voice_plan.get()) {
                voice.notify_accept(calls);
            }
            let mut start = Report::new(ReportKind::Started, "start", "{}");
            start.answerable = false;
            start.evidence = SendEvidence::Sent;
            bound.report(start);
            let work = turn.scoped(invoke_tool(&owner, &turn, &execution));
            let result = tokio::select! {
                biased;
                _ = token.cancelled() => return,
                result = AssertUnwindSafe(work).catch_unwind() => result,
            };
            let mut report = match result {
                Ok(Ok(report)) => report,
                _ => Report::new(
                    ReportKind::Failed,
                    "failure",
                    r#"{"error":"tool callback failed"}"#,
                ),
            };
            report.version = 2;
            report.evidence = SendEvidence::Sent;
            bound.report(report);
        })
    }
}

async fn invoke_tool(
    owner: &DuplexReActAgent,
    turn: &Turn,
    execution: &Execution,
) -> PortResult<Report> {
    let ctx = context::current(owner, turn).await?;
    let mut callback = turn.context(owner, &ctx);
    let messages = tools::invoke_tools(
        &mut callback,
        owner.duplex_ability_manager(),
        &[host_call(&execution.call)],
        Some(turn.host.get_inner()),
        Some(owner.card().id()),
    )
    .await;
    let value = messages
        .first()
        .map(|m| m.content.clone())
        .unwrap_or(Value::Null);
    if let Some(voice) = turn.voice.as_ref() {
        voice.notify_result(&execution.call.call_id, &execution.call.name, text(&value));
    }
    let mut result = Report::new(ReportKind::Completed, "result", value.to_string());
    if let Some(forced) = finish::try_consume_force_finish(&mut callback) {
        result.prepared_text = Some(answer_text(&forced));
        lock(&turn.outcome).forced = Some(forced);
    }
    Ok(result)
}
