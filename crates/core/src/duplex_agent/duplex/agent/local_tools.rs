//! 仅派发当前智能体已声明的工具。设备参数只在实际调用前注入，不能写回模型历史。
use super::*;
use crate::common::TagMatchStrategy;
use crate::tools::ToolSessionChannel;

struct TurnChannel<'a> {
    turn: &'a InputPorts,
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
        let Some(output) = &self.turn.reply.output else {
            return Ok(());
        };
        if matches!(chunk_type, "answer" | "error" | "cancelled" | "llm_output") {
            return Err(format!("reserved agent stream type: {chunk_type}"));
        }
        let frame = OutputSchema::new(chunk_type, index, payload);
        output
            .send(StreamFrame::Raw(frame))
            .await
            .map_err(|_| "turn stream closed".to_owned())
    }
}

pub(super) async fn dispatch(
    agent_id: &str,
    turn: &InputPorts,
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
