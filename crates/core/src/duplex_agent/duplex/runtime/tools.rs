//! 模型只能调用当前智能体声明、并由 Runner 按相同标签注册的本地工具。
use super::*;
use crate::agent_base::ability::parse_tool_args;
use crate::agent_base::rail::{step_shortcut, AgentCallbackEvent as Event};
use crate::common::TagMatchStrategy;
use crate::tools::ToolSessionChannel;

struct TurnChannel<'a> {
    turn: &'a Turn,
    agent_id: &'a str,
}

#[async_trait]
impl ToolSessionChannel for TurnChannel<'_> {
    fn channel_session_id(&self) -> &str {
        &self.turn.session_id
    }

    fn channel_agent_id(&self) -> Option<&str> {
        Some(self.agent_id)
    }

    async fn emit_stream_chunk(
        &self,
        chunk_type: &str,
        index: u32,
        payload: Value,
    ) -> Result<(), String> {
        // 工具进度随本轮流转发，普通调用只收集最终结果。终态只能由会话提交产生。
        if !self.turn.stream {
            return Ok(());
        }
        if matches!(chunk_type, "answer" | "error" | "cancelled" | "llm_output") {
            return Err(format!("reserved agent stream type: {chunk_type}"));
        }
        let frame = OutputSchema::new(chunk_type, index, payload);
        self.turn
            .output
            .send(StreamFrame::Raw(frame))
            .await
            .map_err(|_| "turn stream closed".to_owned())
    }
}

#[async_trait]
impl Tools for Ports {
    async fn refresh(&self, _tenant: &str, _source: &str) -> PortResult<HashMap<String, Policy>> {
        Ok(lock(&self.policy_names)
            .iter()
            .cloned()
            .map(|name| {
                (
                    name,
                    Policy {
                        window_eligible: true,
                        progress_allowed: true,
                        ..Default::default()
                    },
                )
            })
            .collect())
    }

    fn execute(&self, execution: Execution, bound: BoundCall) -> Handle {
        let turn = lock(&self.active)
            .groups
            .get(&execution.group_id)
            .and_then(Weak::upgrade);
        let agent_id = self.agent_id.clone();
        Handle::spawn(move |token| async move {
            let Some(turn) = turn else {
                bound.report(Report::new(
                    ReportKind::Failed,
                    "released",
                    json!({"error":"turn released"}).to_string(),
                ));
                return;
            };
            // Java 本地工具可能有副作用。同一回合内串行执行，不占用其他会话的锁。
            let _guard = tokio::select! {
                biased;
                _ = token.cancelled() => return,
                guard = turn.serial_tools.lock() => guard,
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

            let call = &execution.call;
            let work = invoke_tool(&agent_id, &turn, call);
            let result = tokio::select! {
                biased;
                _ = token.cancelled() => return,
                result = AssertUnwindSafe(work).catch_unwind() => result,
            };
            let (kind, value) = match result {
                Ok(Ok(value)) => (ReportKind::Completed, value),
                Ok(Err(reason)) => (ReportKind::Failed, reason),
                Err(_) => (ReportKind::Failed, "tool callback failed".to_owned()),
            };
            if let Some(voice) = &turn.voice {
                voice.notify_result(&call.call_id, &call.name, value.clone());
            }
            let mut report = Report::new(kind, "result", Value::String(value).to_string());
            report.version = 2;
            report.evidence = SendEvidence::Sent;
            bound.report(report);
        })
    }
}

async fn invoke_tool(agent_id: &str, turn: &Turn, call: &Call) -> Result<String, String> {
    let card = turn
        .cards
        .get(&call.name)
        .ok_or_else(|| format!("undeclared tool {}", call.name))?;
    let arguments = parse_tool_args(&call.arguments_json);
    let Some(hooks) = &turn.hooks else {
        return dispatch(agent_id, turn, card, call, arguments)
            .await
            .map(tool_output);
    };
    let mut ctx = hooks.context(json!({
        "tool_call": host_call(call), "tool_name": call.name, "tool_args": arguments,
        "tool_result": null, "tool_msg": null,
    }));
    hooks
        .fire(Event::BeforeToolCall, &mut ctx)
        .await
        .map_err(|e| e.to_string())?;
    let shortcut =
        step_shortcut::take_tool_shortcut(&ctx, &call.call_id).map_err(|e| e.to_string())?;
    let value = if let Some(shortcut) = shortcut {
        shortcut.result
    } else {
        let args = ctx.inputs.get("tool_args").cloned().unwrap_or(arguments);
        match dispatch(agent_id, turn, card, call, args).await {
            Ok(value) => value,
            Err(error) => {
                ctx.exception = Some(error.clone());
                hooks
                    .fire(Event::OnToolException, &mut ctx)
                    .await
                    .map_err(|e| e.to_string())?;
                ctx.inputs
                    .get("tool_result")
                    .filter(|v| !v.is_null())
                    .cloned()
                    .ok_or(error)?
            }
        }
    };
    let fields = ctx
        .inputs
        .as_object_mut()
        .ok_or_else(|| "expected object in tool callback inputs".to_owned())?;
    fields.insert("tool_result".into(), value);
    hooks
        .fire(Event::AfterToolCall, &mut ctx)
        .await
        .map_err(|e| e.to_string())?;
    Ok(tool_output(
        ctx.inputs
            .get_mut("tool_result")
            .map(Value::take)
            .unwrap_or_default(),
    ))
}

async fn dispatch(
    agent_id: &str,
    turn: &Turn,
    card: &ToolCard,
    call: &Call,
    mut arguments: Value,
) -> Result<Value, String> {
    let host_turn_id = &turn.host_turn_id;
    let id = if card.id().is_empty() {
        card.name()
    } else {
        card.id()
    };
    let abilities = &turn.state.abilities;
    let tool = if let Some(tool) = abilities.local_tool(&call.name) {
        tool
    } else if abilities.allows_global_tools() {
        let registry = crate::global_tool_registry::global().ok_or("tool registry unavailable")?;
        let tool = registry.read().await.get_tool_with_tag(
            id,
            &[agent_id.to_owned()],
            TagMatchStrategy::All,
        );
        tool.ok_or_else(|| format!("tool {} is not registered for this agent", call.name))?
    } else {
        return Err(format!("no local implementation for tool {}", call.name));
    };
    // 仅在交给本地设备时附加关联标识，模型参数和写入历史的工具计划保持原样。
    if !host_turn_id.is_empty() && abilities.inject_host_tool_call_id_enabled() {
        if let Value::Object(args) = &mut arguments {
            args.insert("_ojw_host_tool_call_id".into(), json!(call.call_id));
            args.insert("_ojw_turn_id".into(), json!(host_turn_id));
        }
    }
    if turn.hooks.is_some() {
        tool.invoke_with_channel(&TurnChannel { turn, agent_id }, arguments)
            .await
    } else {
        tool.invoke(arguments).await
    }
    .map_err(|e| e.to_string())
}

fn tool_output(value: Value) -> String {
    for key in ["output", "response", "result"] {
        if let Some(content) = value
            .get(key)
            .filter(|v| !v.is_null() && !text(v).trim().is_empty())
        {
            return text(content);
        }
    }
    text(&value)
}
