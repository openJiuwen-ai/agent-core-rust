//! 单 Agent duplex turn 执行器。
//!
//! 把通用的 [`DuplexTurnRegistry`] 绑定到一个存活的 [`DuplexReActAgent`]。
//! 与团队运行时不同，所有前台 turn 都跑在 Agent 的 **base** session 上，
//! 因此 controller 的 UA gate、占位扫描和 late-result 合并 rail 看到的是同一段
//! 对话。新的前台 turn 会接管当前 turn；随后到达的 DA/工具迟到真实结果会在
//! 后继 turn 的下一次模型调用前替换进其上下文，最终产出一句合并回答。
//!
//! turn 的生命周期与事件由 registry 负责；本模块只提供执行器。JNI/Java 宿主
//! 构造 [`SingleAgentTurnExecutor`] 后调用
//! `DuplexTurnRegistry::global().start_turn(...)`。

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::Mutex as AsyncMutex;

use crate::agent_base::base_agent::BaseAgent;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::controller_output_converter::ControllerOutputConverter;
use crate::controller::task::{TaskFilter, TaskStatus};
use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
use crate::duplexagent::local_async::{CancelReason, LocalAsyncToolService};
use crate::duplexagent::react::late_tool_result_merge_rail::{
    apply_late_result, LateResultApply, LateResultMode, LateToolResult, LateToolResultMergeRail,
    MergedNote, MergedNoteStore,
};
use crate::models::message::BaseMessage;
use crate::runner::duplex_turn_support::supersede_duplex_turn;
use crate::runner::duplex_turns::{
    merge_window_close, readable_tool_output, DuplexTurnContext, DuplexTurnExecutor,
    MergeWindowReturned, SupersedeAck, SupersedeRequest, TurnCancelReason, TurnKind,
    TEAM_TURN_ID_KEY,
};
use crate::session::{create_agent_session, SessionApi};

/// Per-turn steer queue. `send_input` only enqueues text; `run_turn` drains
/// the queue after its current round and runs one merged follow-up round.
#[derive(Default)]
struct SteerCapture {
    pending: AsyncMutex<Vec<String>>,
}

impl SteerCapture {
    async fn push(&self, query: String) {
        self.pending.lock().await.push(query);
    }

    async fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.pending.lock().await)
    }
}

/// 在存活的单个 [`DuplexReActAgent`] 上执行一轮 duplex turn。
pub struct SingleAgentTurnExecutor {
    agent: Arc<DuplexReActAgent>,
    agent_id: String,
    steer: Arc<SteerCapture>,
}

impl SingleAgentTurnExecutor {
    /// 为存活的单 `DuplexReActAgent` 创建 turn 执行器。
    ///
    /// 调用前需先通过 [`prepare_single_agent_turn`] 注册 late-result 合并 rail。
    pub fn new(agent: Arc<DuplexReActAgent>) -> Self {
        let agent_id = agent.card().id().to_string();
        Self {
            agent,
            agent_id,
            steer: Arc::new(SteerCapture::default()),
        }
    }

    /// Invoke the agent on the shared base session. Every foreground round of
    /// one conversation uses the same session id so the controller's UA gate,
    /// placeholder scan, and late-result store all key on one context.
    async fn invoke(&self, context: &DuplexTurnContext, query: String) -> Result<Value, BaseError> {
        let session = create_agent_session(Some(&context.session_id), Some(&self.agent_id));
        // Stamp the turn id so the duplex ability manager can inject
        // `_ojw_turn_id` into local tool args (per-turn merge group; a newer
        // turn's `beginLocalDaTurn` must not retag an older in-flight call).
        let mut state = HashMap::new();
        state.insert(
            TEAM_TURN_ID_KEY.to_string(),
            Value::String(context.turn_id.clone()),
        );
        if let Err(error) = session.update_state(&state) {
            log::warn!(
                "[duplex-agent-turn] failed to stamp turn id {}: {}",
                context.turn_id,
                error.message()
            );
        }
        let inputs = json!({
            "query": query,
            "conversation_id": context.session_id,
        });
        let output = self.agent.invoke_controller(inputs, &session).await?;
        Ok(ControllerOutputConverter::to_invoke_result(Some(&output)))
    }

    /// Replace the shared context's synthetic in-flight `T*` (and its `A*`
    /// closure) with the real result carried by a background-completion
    /// request. The rail's store may already have been cleared by the
    /// successor's session cleanup, so this is done synchronously from the
    /// request payload.
    async fn apply_background_late_result(&self, context: &DuplexTurnContext) {
        let Some(late) = context.message.get("late_tool_result") else {
            return;
        };
        let Some(call_id) = late
            .get("call_id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
        else {
            return;
        };
        let entry = LateToolResult {
            session_id: context.session_id.clone(),
            call_id: call_id.to_string(),
            tool_name: late
                .get("tool_name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            user_query: late
                .get("user_query")
                .and_then(Value::as_str)
                .map(str::to_string),
            output: late
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            source_turn_id: context.turn_id.clone(),
            background_on_miss: false,
            mode: LateResultMode::ToolResult,
        };
        let engine_handle = self.agent.context_engine();
        let mut engine = engine_handle.lock().await;
        let Some(existing) = engine.get_context(&context.session_id).cloned() else {
            return;
        };
        let Ok(Value::Array(mut messages)) = serde_json::to_value(existing.get_messages()) else {
            return;
        };
        if apply_late_result(&mut messages, &entry) != LateResultApply::Patched {
            return;
        }
        let Ok(updated) = serde_json::from_value::<Vec<BaseMessage>>(Value::Array(messages)) else {
            return;
        };
        let mut repaired = existing;
        repaired.set_messages(updated);
        engine.update_context(&context.session_id, repaired);
        log::info!(
            "[duplex-agent-turn] repaired late tool result in shared context \
             turn={} callId={}",
            context.turn_id,
            call_id
        );
    }

    /// Inject a tool result that returned inside the merge window into the
    /// shared context, replacing the synthetic in-flight `T*`/`A*` pair. The
    /// merge follow-up model call then answers with the real result.
    async fn apply_window_result(&self, context: &DuplexTurnContext, result: &MergeWindowReturned) {
        let entry = LateToolResult {
            session_id: context.session_id.clone(),
            call_id: result.call_id.clone(),
            tool_name: result.tool_name.clone(),
            user_query: None,
            output: result.output.clone(),
            source_turn_id: context.turn_id.clone(),
            background_on_miss: false,
            mode: LateResultMode::ToolResult,
        };
        let engine_handle = self.agent.context_engine();
        let mut engine = engine_handle.lock().await;
        let Some(existing) = engine.get_context(&context.session_id).cloned() else {
            return;
        };
        let Ok(Value::Array(mut messages)) = serde_json::to_value(existing.get_messages()) else {
            return;
        };
        let outcome = apply_late_result(&mut messages, &entry);
        if outcome != LateResultApply::Patched {
            log::info!(
                "[duplex-turn] window result not patched turn={} callId={} outcome={:?}",
                context.turn_id,
                result.call_id,
                outcome
            );
            return;
        }
        let Ok(updated) = serde_json::from_value::<Vec<BaseMessage>>(Value::Array(messages)) else {
            return;
        };
        let mut repaired = existing;
        repaired.set_messages(updated);
        engine.update_context(&context.session_id, repaired);
        log::info!(
            "[duplex-turn] merged window result into shared context \
             turn={} callId={}",
            context.turn_id,
            result.call_id
        );
    }
}

#[async_trait]
impl DuplexTurnExecutor for SingleAgentTurnExecutor {
    fn supports_staging_background(&self) -> bool {
        true
    }

    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        log::info!(
            "[duplex-agent-turn] run_turn enter turn={} session={} kind={}",
            context.turn_id,
            context.session_id,
            context.kind.as_str()
        );
        MergedNoteStore::clear(&context.session_id, &context.turn_id);
        // A background completion for a direct tool carries the real result in
        // its request. Repair the shared context's synthetic `T*`/`A*` pair
        // before the model call so the transcript stays `UATAUATA`.
        log::info!(
            "[duplex-agent-turn] run_turn repairing late result turn={} has_late={}",
            context.turn_id,
            context.message.get("late_tool_result").is_some()
        );
        self.apply_background_late_result(&context).await;
        log::info!(
            "[duplex-agent-turn] run_turn starting invoke turn={}",
            context.turn_id
        );
        let original_query = context
            .message
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let mut last_answer = self.invoke(&context, original_query.clone()).await;
        // Same-turn steer: one merged follow-up round per batch of steer
        // texts. The follow-up is a normal invocation on the same base
        // session after the current round returned.
        loop {
            let steers = self.steer.take().await;
            if steers.is_empty() {
                break;
            }
            let steer_text = steers.join("；");
            let merged_query = if original_query.is_empty() {
                format!("（插话）{steer_text}。请在最终回答中涵盖插话内容，用一句简洁的中文回答。")
            } else {
                format!(
                    "（插话）{steer_text}。请在最终回答中同时涵盖原始请求“{original_query}”和插话内容，用一句简洁的中文回答。"
                )
            };
            log::info!(
                "[duplex-agent-turn] steer follow-up turn={} steers={:?}",
                context.turn_id,
                steers
            );
            match self.invoke(&context, merged_query).await {
                Ok(answer) if has_visible_answer(&answer) && !is_handoff_result(&answer) => {
                    last_answer = Ok(answer);
                }
                Ok(answer) => {
                    if last_answer
                        .as_ref()
                        .map(|value| !has_visible_answer(value))
                        .unwrap_or(true)
                    {
                        last_answer = Ok(answer);
                    }
                }
                Err(error) => {
                    log::warn!(
                        "[duplex-agent-turn] steer follow-up failed turn={}: {}",
                        context.turn_id,
                        error.message()
                    );
                    if last_answer.is_err() {
                        return Err(error);
                    }
                }
            }
        }
        // The rail merged a taken-over turn's real result into this turn, but
        // the model may still answer only the new request. Run one explicit
        // merge round so `TURN_MERGED` is genuinely one merged broadcast.
        if context.kind == TurnKind::Foreground {
            // Merge window: wait at finalization for the superseded turn's
            // tool results, inject them into the shared context, and let the
            // merge follow-up below fold them into one answer.
            let (returned, pending) = merge_window_close(
                &context.session_id,
                &context.turn_id,
                context.merge_window_ms,
            )
            .await;
            log::info!(
                "[duplex-turn] merge window executor turn={} returned={} pending={}",
                context.turn_id,
                returned.len(),
                pending.len()
            );
            for result in &returned {
                self.apply_window_result(&context, result).await;
                MergedNoteStore::put(
                    &context.session_id,
                    &context.turn_id,
                    MergedNote {
                        tool_name: result.tool_name.clone(),
                        user_query: None,
                        output: readable_tool_output(&result.output),
                    },
                );
            }
            for (call_id, tool_name) in &pending {
                MergedNoteStore::put(
                    &context.session_id,
                    &context.turn_id,
                    MergedNote {
                        tool_name: tool_name.clone(),
                        user_query: None,
                        output: format!("正在后台执行…（{call_id}）"),
                    },
                );
            }
        }
        if let Some(answer) = last_answer.as_ref().ok().and_then(visible_text) {
            let missing: Vec<MergedNote> =
                MergedNoteStore::take(&context.session_id, &context.turn_id)
                    .into_iter()
                    .filter(|note| {
                        let output = note.output.trim();
                        !output.is_empty() && !answer.contains(output)
                    })
                    .collect();
            if !missing.is_empty() {
                log::info!(
                    "[duplex-agent-turn] merged result missing from answer; \
                     merge follow-up turn={} notes={}",
                    context.turn_id,
                    missing.len()
                );
                match self
                    .invoke(&context, merge_followup_prompt(&answer, &missing))
                    .await
                {
                    Ok(merged) if has_visible_answer(&merged) && !is_handoff_result(&merged) => {
                        log::info!(
                            "[duplex-turn] merge follow-up produced merged answer turn={}",
                            context.turn_id
                        );
                        last_answer = Ok(merged);
                    }
                    Ok(_) => log::info!(
                        "[duplex-turn] merge follow-up gave no visible answer turn={}",
                        context.turn_id
                    ),
                    Err(error) => log::info!(
                        "[duplex-turn] merge follow-up failed turn={}: {}",
                        context.turn_id,
                        error.message()
                    ),
                }
            }
        }
        match last_answer {
            // Never expose the internal sentinel to the host.
            Ok(value) if is_handoff_result(&value) => Ok(json!({
                "result_type": "answer",
                "output": "本轮未生成可播报的回答，请重试。",
            })),
            other => other,
        }
    }

    async fn send_input(
        &self,
        context: &DuplexTurnContext,
        message: Value,
    ) -> Result<(), BaseError> {
        let query = message
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if query.is_empty() {
            return Err(build_error(StatusCode::Error, "steer query is required"));
        }
        self.steer.push(query.clone()).await;
        log::info!(
            "[duplex-agent-turn] steer queued turn={} text={}",
            context.turn_id,
            query
        );
        Ok(())
    }

    async fn supersede_turn(
        &self,
        context: &DuplexTurnContext,
        request: SupersedeRequest,
    ) -> Result<SupersedeAck, BaseError> {
        Ok(supersede_duplex_turn(&self.agent, &context.session_id, &request).await)
    }

    async fn cancel_turn(&self, context: &DuplexTurnContext, reason: TurnCancelReason) {
        match reason {
            TurnCancelReason::Explicit => {
                // Local async DA tasks are keyed by the same turn id as their
                // merge group; cancel the whole group. Then best-effort stop
                // the controller's React tasks.
                let cancelled = LocalAsyncToolService::global()
                    .cancel_by_group(
                        &context.session_id,
                        &context.turn_id,
                        CancelReason::Explicit,
                    )
                    .await
                    .unwrap_or(0);
                let controller = self.agent.controller();
                let task_manager = controller.task_manager();
                let tasks = task_manager
                    .get_task(&TaskFilter::by_session_id(&context.session_id))
                    .await
                    .unwrap_or_default();
                for task in tasks {
                    if !matches!(
                        task.status,
                        TaskStatus::Submitted | TaskStatus::Working | TaskStatus::Waiting
                    ) {
                        continue;
                    }
                    let stopped = controller.task_scheduler().cancel_task(&task.task_id).await;
                    if !stopped {
                        task_manager
                            .update_task_status(&task.task_id, TaskStatus::Canceled, None)
                            .await;
                    }
                }
                log::info!(
                    "[duplex-agent-turn] explicit cancel turn={} local_async_cancelled={}",
                    context.turn_id,
                    cancelled
                );
            }
            TurnCancelReason::Superseded => {
                // Leave in-flight work running: its late real result is
                // routed into the successor by the merge rail.
                log::info!(
                    "[duplex-agent-turn] superseded turn={}; late results merge into successor",
                    context.turn_id
                );
            }
        }
    }
}

/// 在单个 Agent 上注册 late-result 合并 rail。
///
/// 必须在 Agent 构建完成后、第一轮 turn 开始前调用一次。rail 会在后继 turn
/// 的下一次模型调用中，把异步工具的 `accepted` T（或合成占位）替换为真实结果。
///
/// # Errors
///
/// rail 注册失败时返回 [`BaseError`]。
pub async fn prepare_single_agent_turn(agent: &Arc<DuplexReActAgent>) -> Result<(), BaseError> {
    agent
        .register_rail_shared(Box::new(LateToolResultMergeRail::new(
            agent.context_engine(),
        )))
        .await?;
    Ok(())
}

/// First user-visible text in a `to_invoke_result` value.
fn visible_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => (!text.trim().is_empty()).then(|| text.clone()),
        Value::Array(items) => items.iter().find_map(visible_text),
        Value::Object(map) => {
            for key in ["output", "response", "answer", "text", "content"] {
                if let Some(text) = map.get(key).and_then(visible_text) {
                    return Some(text);
                }
            }
            None
        }
        _ => None,
    }
}

fn merge_followup_prompt(answer: &str, notes: &[MergedNote]) -> String {
    let mut prompt = String::from("请把下面的结果合并成一句简洁的中文回答，不要遗漏任何一项：\n");
    prompt.push_str(&format!("- 当前回答：{}\n", answer.trim()));
    for note in notes {
        let request = note
            .user_query
            .as_deref()
            .filter(|query| !query.trim().is_empty())
            .unwrap_or(&note.tool_name);
        if note.output.starts_with("正在后台执行") {
            prompt.push_str(&format!(
                "- 上一轮被接管的请求「{request}」仍在后台执行中：{}；\
                 回答时必须说明它还在后台执行，不要声称已完成。\n",
                note.output.trim()
            ));
        } else {
            prompt.push_str(&format!(
                "- 上一轮被接管的请求「{request}」已完成：{}\n",
                note.output.trim()
            ));
        }
    }
    prompt
}

/// 递归扫描 handoff sentinel 的最大深度，防止异常嵌套结构导致栈溢出。
const MAX_HANDOFF_SCAN_DEPTH: u8 = 8;

fn has_visible_answer(value: &Value) -> bool {
    visible_text(value).is_some()
}

fn is_handoff_result(value: &Value) -> bool {
    fn walk(value: &Value, depth: u8) -> bool {
        if depth > MAX_HANDOFF_SCAN_DEPTH {
            return false;
        }
        match value {
            Value::String(text) => text.eq_ignore_ascii_case("background_delegation_handoff"),
            Value::Array(items) => items.iter().any(|item| walk(item, depth + 1)),
            Value::Object(map) => {
                if map
                    .get("result_type")
                    .and_then(Value::as_str)
                    .map(|text| text.eq_ignore_ascii_case("background_delegation_handoff"))
                    .unwrap_or(false)
                {
                    return true;
                }
                map.values().any(|item| walk(item, depth + 1))
            }
            _ => false,
        }
    }
    walk(value, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_base::agent_card::AgentCard;
    use crate::agent_base::react_config::ReActConfig;
    use crate::controller::schema::controller_output::{
        ControllerOutputChunk, ControllerOutputPayload,
    };
    use crate::controller::schema::data_frame::DataFrame;
    use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
    use crate::duplexagent::scheduler::duplex_task_executor::DuplexTaskExecutor;
    use crate::runner::duplex_turns::{
        DuplexTurnConfig, DuplexTurnRegistry, DuplexTurnStartRequest, DuplexTurnStatus,
    };
    use crate::session::TaskScopedAgentSessionApi;
    use std::sync::Mutex;
    use std::time::Duration;

    fn runtime_config() -> ReactRuntimeConfig {
        let mut rc = ReActConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        ReactRuntimeConfig::new(rc, "system prompt")
    }

    struct EchoExecutor {
        sessions: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait]
    impl DuplexTaskExecutor for EchoExecutor {
        async fn execute_ability(
            &self,
            _task_id: &str,
            session: Arc<TaskScopedAgentSessionApi>,
        ) -> Result<Vec<ControllerOutputChunk>, String> {
            self.sessions
                .lock()
                .expect("sessions lock")
                .push(session.session_id().to_string());
            Ok(vec![ControllerOutputChunk::new(
                0,
                ControllerOutputPayload::task_completion(vec![DataFrame::text("echo-result")]),
            )
            .with_last_chunk()])
        }
    }

    async fn wait_status(registry: &DuplexTurnRegistry, turn_id: &str, want: DuplexTurnStatus) {
        for _ in 0..2_000 {
            if registry
                .turn_status(turn_id)
                .map(|snapshot| snapshot.status == want.as_str())
                .unwrap_or(false)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        panic!(
            "turn {turn_id} did not reach {}: {:?}",
            want.as_str(),
            registry.turn_status(turn_id)
        );
    }

    #[tokio::test]
    async fn single_agent_turn_runs_on_the_base_session() {
        let agent = Arc::new(
            DuplexReActAgent::new(
                AgentCard::new("system-agent", "system-agent", "single duplex agent"),
                runtime_config(),
                None,
            )
            .await
            .expect("agent builds"),
        );
        let seen = Arc::new(Mutex::new(Vec::new()));
        agent
            .controller()
            .add_task_executor(
                "react",
                Arc::new(EchoExecutor {
                    sessions: Arc::clone(&seen),
                }),
            )
            .await;

        prepare_single_agent_turn(&agent)
            .await
            .expect("rail registers");
        let executor = Arc::new(SingleAgentTurnExecutor::new(Arc::clone(&agent)));
        let registry = DuplexTurnRegistry::new(DuplexTurnConfig::default());
        let turn = registry
            .start_turn(
                executor,
                DuplexTurnStartRequest::new("conv-1", json!({"query": "hi"})),
            )
            .expect("turn admitted");
        wait_status(&registry, &turn.turn_id, DuplexTurnStatus::Completed).await;
        assert_eq!(
            seen.lock().expect("sessions lock").as_slice(),
            ["conv-1".to_string()],
            "the turn runs on the shared base session"
        );
    }
}
