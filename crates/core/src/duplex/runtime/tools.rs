//! 模型只能调用当前智能体声明、并由 Runner 按相同标签注册的本地工具。
use super::*;
use crate::agent_base::ability::parse_tool_args;
use crate::common::TagMatchStrategy;

#[async_trait]
impl Tools for Ports {
    async fn refresh(&self, _tenant: &str, _source: &str) -> PortResult<HashMap<String, Policy>> {
        Ok(lock(&self.tools)
            .keys()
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
        let card = lock(&self.tools).get(&execution.call.name).cloned();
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
            let work = invoke_tool(&agent_id, &turn.host_turn_id, card, call);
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

async fn invoke_tool(
    agent_id: &str,
    host_turn_id: &str,
    card: Option<ToolCard>,
    call: &Call,
) -> Result<String, String> {
    let card = card.ok_or_else(|| format!("undeclared tool {}", call.name))?;
    let id = if card.id().is_empty() {
        card.name()
    } else {
        card.id()
    };
    let registry = crate::global_tool_registry::global().ok_or("tool registry unavailable")?;
    let tool = registry
        .read()
        .await
        .get_tool_with_tag(id, &[agent_id.to_owned()], TagMatchStrategy::All)
        .ok_or_else(|| format!("tool {} is not registered for this agent", call.name))?;
    // 仅在交给本地设备时附加关联标识，模型参数和写入历史的工具计划保持原样。
    let mut arguments = parse_tool_args(&call.arguments_json);
    if !host_turn_id.is_empty() {
        if let Value::Object(args) = &mut arguments {
            args.insert("_ojw_host_tool_call_id".into(), json!(call.call_id));
            args.insert("_ojw_turn_id".into(), json!(host_turn_id));
        }
    }
    let value = tool.invoke(arguments).await.map_err(|e| e.to_string())?;
    for key in ["output", "response", "result"] {
        if let Some(content) = value
            .get(key)
            .filter(|v| !v.is_null() && !text(v).trim().is_empty())
        {
            return Ok(text(content));
        }
    }
    Ok(text(&value))
}
