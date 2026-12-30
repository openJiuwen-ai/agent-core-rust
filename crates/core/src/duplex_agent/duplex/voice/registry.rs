//! 首轮音频和转写绑定在当前调用上，控制器启动任务前将它们交给对应轮次。

use super::parser::format_compact_tool_calls;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::voice::{
    AudioFcPort, AudioFcRequest, AudioFormat, AudioSegment, FcOutcome, FcStreamSink, TextFcRequest,
    TextFcRound, VoiceHistoryMessage, VoiceToolResult, VoiceToolResultSummarizer,
    VoiceTurnListener,
};
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::tool_call::ToolCall;

/// Voice FC reject 的终态标记；由 `VoiceAgentTurnExecutor` 识别并转成 reject。
pub const VOICE_REJECT_SENTINEL: &str = "__VOICE_REJECT__";

/// 一次 voice turn 的模型侧上下文。
pub struct VoiceTurnContext {
    pub session_id: String,
    pub turn_id: String,
    pub utterance_id: String,
    pub transcript: String,
    pub audio: AudioSegment,
    pub fc: Arc<dyn AudioFcPort>,
    pub max_tool_rounds: usize,
    text_rounds: AtomicUsize,
    /// FC 首次 accept（工具调用）只通知宿主一次，用于打断旧 TTS。
    accepted: AtomicBool,
    listener: Option<Arc<dyn VoiceTurnListener>>,
    summarizer: Option<Arc<dyn VoiceToolResultSummarizer>>,
}

impl VoiceTurnContext {
    /// 构造一个 voice turn 上下文。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        session_id: impl Into<String>,
        turn_id: impl Into<String>,
        utterance_id: impl Into<String>,
        transcript: impl Into<String>,
        audio: AudioSegment,
        fc: Arc<dyn AudioFcPort>,
        max_tool_rounds: usize,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            turn_id: turn_id.into(),
            utterance_id: utterance_id.into(),
            transcript: transcript.into(),
            audio,
            fc,
            max_tool_rounds: max_tool_rounds.max(1),
            text_rounds: AtomicUsize::new(0),
            accepted: AtomicBool::new(false),
            listener: None,
            summarizer: None,
        }
    }

    /// 注入宿主模板；用于 `answer_after_tools` 收尾。
    pub fn with_summarizer(mut self, summarizer: Arc<dyn VoiceToolResultSummarizer>) -> Self {
        self.summarizer = Some(summarizer);
        self
    }

    /// 注入宿主监听；`on_tool_call` 在 FC 首次 accept 时触发一次。
    pub fn with_listener(mut self, listener: Arc<dyn VoiceTurnListener>) -> Self {
        self.listener = Some(listener);
        self
    }

    pub(crate) fn notify_result(&self, call_id: &str, name: &str, output: String) {
        if let Some(listener) = &self.listener {
            listener.on_tool_result(
                &self.turn_id,
                &[VoiceToolResult {
                    call_id: call_id.to_owned(),
                    name: name.to_owned(),
                    output,
                }],
            );
        }
    }

    /// 只向监听器报告本轮实际采纳的首批工具调用。
    pub(crate) fn notify_accept(&self, calls: &[ToolCall]) {
        if self.accepted.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(listener) = &self.listener {
            listener.on_tool_call(&self.turn_id, calls);
        }
    }
}

tokio::task_local! {
    static CURRENT_TURN: Arc<VoiceTurnContext>;
}

pub(crate) fn bind_turn<T>(turn: Arc<VoiceTurnContext>, bind: impl FnOnce() -> T) -> T {
    CURRENT_TURN.sync_scope(turn, bind)
}

#[cfg(test)]
pub(crate) async fn with_turn<T>(
    turn: Arc<VoiceTurnContext>,
    run: impl std::future::Future<Output = T>,
) -> T {
    CURRENT_TURN.scope(turn, run).await
}

pub(crate) fn current_turn(
    session: &str,
    turn: &str,
    utterance: &str,
) -> Option<Arc<VoiceTurnContext>> {
    CURRENT_TURN
        .try_with(Arc::clone)
        .ok()
        .filter(|v| v.session_id == session && v.turn_id == turn && v.utterance_id == utterance)
}

/// 文本 FC 续推需要把本轮已有的工具回执还原到调用处。这一步不参与选择播报批次。
fn request_parts(messages: &[BaseMessage]) -> (Vec<VoiceHistoryMessage>, Vec<TextFcRound>) {
    let mut history = Vec::new();
    let mut rounds: Vec<TextFcRound> = Vec::new();
    let mut by_call = HashMap::new();
    let mut current = None;
    for message in messages {
        match message.role.as_str() {
            "user" => {
                current = None;
                history.push(VoiceHistoryMessage {
                    role: "user".to_string(),
                    content: message.content_str(),
                    tool_call_id: None,
                    tool_name: None,
                });
            }
            "assistant" => {
                if let Some(calls) = message
                    .tool_calls
                    .as_ref()
                    .filter(|calls| !calls.is_empty())
                {
                    current = Some(rounds.len());
                    for id in calls.iter().filter_map(|call| call.id.as_deref()) {
                        by_call.insert(id, rounds.len());
                    }
                    rounds.push(TextFcRound {
                        tool_calls: calls.clone(),
                        tool_results: Vec::new(),
                    });
                }
            }
            "tool" => {
                let index = match message.tool_call_id.as_deref() {
                    None | Some("") => current,
                    Some(id) => by_call.get(id).copied(),
                };
                if let Some(index) = index {
                    let round = &mut rounds[index];
                    round
                        .tool_results
                        .push(as_result(message, &round.tool_calls));
                } else {
                    // 合并进来的回执可能来自其他输入，不能给它虚构一条本轮调用。
                    rounds.push(TextFcRound {
                        tool_calls: Vec::new(),
                        tool_results: vec![as_result(message, &[])],
                    });
                }
            }
            _ => {}
        }
    }
    (history, rounds)
}

/// 音频请求只附带已提交的历史，当前输入由 SessionEngine 单独提供。
fn voice_history(messages: &[BaseMessage]) -> Vec<VoiceHistoryMessage> {
    let mut history = Vec::with_capacity(messages.len());
    let mut names = HashMap::new();
    for (i, message) in messages.iter().enumerate() {
        let mut row = VoiceHistoryMessage {
            role: message.role.clone(),
            content: message.content_str(),
            tool_call_id: None,
            tool_name: None,
        };
        match row.role.as_str() {
            "user" => {
                // 旧快照中的拒识标记和对应的噪声都不进入模型历史。
                if messages.get(i + 1).is_some_and(|next| {
                    next.role == "assistant" && next.content_str().trim() == VOICE_REJECT_SENTINEL
                }) {
                    continue;
                }
            }
            "assistant" => {
                if let Some(calls) = message.tool_calls.as_deref().filter(|c| !c.is_empty()) {
                    for call in calls {
                        if let Some(id) = &call.id {
                            names.insert(id, &call.name);
                        }
                    }
                    row.content = format_compact_tool_calls(calls);
                } else if matches!(row.content.trim(), "" | VOICE_REJECT_SENTINEL) {
                    continue;
                }
            }
            "tool" => {
                row.tool_call_id.clone_from(&message.tool_call_id);
                row.tool_name = message
                    .name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        row.tool_call_id
                            .as_ref()
                            .and_then(|id| names.get(id).copied().cloned())
                    })
                    .or_else(|| tool_name_from_output(&row.content));
            }
            _ => continue,
        }
        history.push(row);
    }
    history
}

fn tool_name_from_output(output: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(output).ok()?;
    value
        .get("action")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

fn as_result(message: &BaseMessage, calls: &[ToolCall]) -> VoiceToolResult {
    let call_id = message.tool_call_id.clone().unwrap_or_default();
    let output = message.content_str();
    let name = message
        .name
        .as_ref()
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .or_else(|| {
            calls
                .iter()
                .find(|c| c.id.as_deref() == Some(&call_id))
                .map(|c| c.name.clone())
        })
        .or_else(|| tool_name_from_output(&output))
        .unwrap_or_default();
    VoiceToolResult {
        call_id,
        name,
        output,
    }
}

struct VoiceFcNullSink;

impl FcStreamSink for VoiceFcNullSink {}

/// PRE 匹配只读取本批的真实结果。纯进度批次静默提交，避免误报成功。
pub(crate) fn tool_answer(voice: &VoiceTurnContext, batch: &[BaseMessage]) -> Option<String> {
    if batch.is_empty() {
        return Some(String::new());
    }
    if !voice.fc.answer_after_tools() {
        return None;
    }
    let results: Vec<_> = batch.iter().map(|row| as_result(row, &[])).collect();
    let text = voice
        .summarizer
        .as_ref()
        .and_then(|host| host.summarize(&results))
        .filter(|text| !text.trim().is_empty())
        .or_else(|| summarize_tool_results(&results))
        .unwrap_or_else(|| "暂时无法确认操作结果。".into());
    Some(text)
}

/// 为当前用户轮生成一次音频候选。由会话引擎仲裁后提交历史或派发工具。
pub(crate) async fn generate_audio(
    voice: &VoiceTurnContext,
    prior: &[BaseMessage],
) -> Result<AssistantMessage, BaseError> {
    let request = AudioFcRequest {
        session_id: voice.session_id.clone(),
        utterance_id: voice.utterance_id.clone(),
        transcript: voice.transcript.clone(),
        audio: voice.audio.clone(),
        format: AudioFormat::Wav,
        history: voice_history(prior),
        merged_tool_results: Vec::new(),
        prompt_version: "v1".to_string(),
    };
    outcome_to_message(voice.fc.infer_audio(request, &VoiceFcNullSink).await?)
}

/// 仅在工具批次没有模板答案时调用文本模型。
pub(crate) async fn propose_voice_round(
    voice: &VoiceTurnContext,
    batch: &[BaseMessage],
    prior: &[BaseMessage],
    current: &[BaseMessage],
    tools_allowed: bool,
) -> Result<AssistantMessage, BaseError> {
    if voice.fc.answer_after_tools() {
        return Err(build_error(StatusCode::Error, "tool answer matcher failed"));
    }
    let results: Vec<_> = batch.iter().map(|row| as_result(row, &[])).collect();

    // 仅需要继续工具推理时，还原当前输入的调用链。工具轮数不再用于判断是否发送音频。
    let (current_history, mut rounds) = request_parts(current);
    let mut history = voice_history(prior);
    history.extend(current_history);
    let final_answer = !tools_allowed
        || voice.text_rounds.fetch_add(1, Ordering::Relaxed) >= voice.max_tool_rounds;

    // 保留会话冻结的批次和顺序。跨输入合并的结果单列为一条“工具返回”，
    // 不能挂到本轮的调用上，也不能让最后一条提示只包含最后一个动作。
    if let Some(round) = rounds.last_mut().filter(|round| {
        round.tool_results.is_empty()
            && results.iter().all(|result| {
                round
                    .tool_calls
                    .iter()
                    .any(|call| call.id.as_deref() == Some(result.call_id.as_str()))
            })
    }) {
        round.tool_results = results;
    } else {
        rounds.push(TextFcRound {
            tool_calls: Vec::new(),
            tool_results: results,
        });
    }
    let mut request = TextFcRequest {
        session_id: voice.session_id.clone(),
        turn_id: voice.turn_id.clone(),
        history,
        rounds,
        final_answer,
    };
    // 普通工具轮返回畸形调用时，仅重试一次无工具的摘要。收尾轮无法再次执行工具。
    if !request.final_answer {
        match voice
            .fc
            .infer_text(request.clone(), &VoiceFcNullSink)
            .await?
        {
            FcOutcome::Error { reason } => log::warn!("[voice-fc] text round failed: {reason}"),
            outcome => return outcome_to_message(outcome),
        }
        request.final_answer = true;
    }
    let fallback = request
        .rounds
        .last()
        .and_then(|round| summarize_tool_results(&round.tool_results));
    match voice.fc.infer_text(request, &VoiceFcNullSink).await {
        Ok(FcOutcome::Answer { text }) if !text.trim().is_empty() => {
            Ok(AssistantMessage::new(&text))
        }
        Err(error) if final_answer => Err(error),
        _ => Ok(fallback_answer(fallback)),
    }
}

fn outcome_to_message(outcome: FcOutcome) -> Result<AssistantMessage, BaseError> {
    match outcome {
        FcOutcome::Answer { text } => {
            if text.trim().is_empty() {
                return Err(build_error(
                    StatusCode::Error,
                    "voice FC returned an empty answer",
                ));
            }
            Ok(AssistantMessage::new(&text))
        }
        FcOutcome::ToolCalls { calls } => {
            if calls.is_empty() {
                return Err(build_error(
                    StatusCode::Error,
                    "voice FC returned empty tool calls",
                ));
            }
            Ok(AssistantMessage::with_tool_calls("", calls))
        }
        FcOutcome::Reject { reason } => {
            let mut message = AssistantMessage::new(VOICE_REJECT_SENTINEL);
            message.metadata = Some(serde_json::json!({
                "voice_outcome": "reject",
                "reason": reason,
            }));
            Ok(message)
        }
        FcOutcome::Error { reason } => Err(build_error(StatusCode::Error, reason)),
    }
}

fn fallback_answer(fallback: Option<String>) -> AssistantMessage {
    AssistantMessage::new(fallback.as_deref().unwrap_or("暂时无法确认操作结果。"))
}

fn summarize_tool_results(results: &[VoiceToolResult]) -> Option<String> {
    let mut actions = Vec::new();
    for result in results {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&result.output) {
            collect_actions(&value, &mut actions);
        }
    }
    let mut seen = std::collections::HashSet::new();
    actions.retain(|action| seen.insert(action.clone()));
    if actions.is_empty() {
        None
    } else {
        Some(format!("已执行：{}。", actions.join("；")))
    }
}

fn collect_actions(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            if map.get("error").is_some_and(|v| !v.is_null())
                || map.get("ok").and_then(|v| v.as_bool()) == Some(false)
                || map.get("success").and_then(|v| v.as_bool()) == Some(false)
            {
                return;
            }
            if let Some(action) = map.get("action").and_then(serde_json::Value::as_str) {
                let target = map
                    .get("target")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let value_text = map.get("value").map(json_scalar).unwrap_or_default();
                let detail = match (target.is_empty(), value_text.is_empty()) {
                    (true, true) => action.to_string(),
                    (true, false) => format!("{action}({value_text})"),
                    (false, true) => format!("{action}({target})"),
                    (false, false) => format!("{action}({target}={value_text})"),
                };
                out.push(detail);
            } else {
                for child in map.values() {
                    collect_actions(child, out);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_actions(item, out);
            }
        }
        _ => {}
    }
}

fn json_scalar(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use serde_json::json;

    use super::*;
    use crate::duplexagent::voice::{
        AudioFcRequest, FcOutcome, FcStreamSink, TextFcRequest, VoiceResult,
    };

    struct NoopFc;

    #[async_trait]
    impl AudioFcPort for NoopFc {
        async fn infer_audio(
            &self,
            _request: AudioFcRequest,
            _sink: &dyn FcStreamSink,
        ) -> VoiceResult<FcOutcome> {
            Ok(FcOutcome::Reject {
                reason: "test".to_string(),
            })
        }

        async fn infer_text(
            &self,
            _request: TextFcRequest,
            _sink: &dyn FcStreamSink,
        ) -> VoiceResult<FcOutcome> {
            Ok(FcOutcome::Answer {
                text: String::new(),
            })
        }
    }

    fn user(text: &str) -> BaseMessage {
        BaseMessage {
            role: "user".to_string(),
            content: json!(text),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn tool(call_id: &str, name: &str, output: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".to_string(),
            content: json!(output),
            name: Some(name.to_string()),
            tool_call_id: Some(call_id.to_string()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn assistant_calls(calls: Vec<ToolCall>) -> BaseMessage {
        BaseMessage {
            role: "assistant".to_string(),
            content: json!(""),
            name: None,
            tool_call_id: None,
            tool_calls: Some(calls),
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn splits_history_and_tool_rounds() {
        let call = ToolCall::new("c1", "setFanSpeed", "{\"value\":3}");
        let messages = vec![
            user("上一轮"),
            assistant_calls(vec![call.clone()]),
            tool("c1", "setFanSpeed", "{\"ok\":true}"),
            user("风量调到3档"),
        ];
        let (history, rounds) = request_parts(&messages);
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].content, "上一轮");
        assert_eq!(history[1].content, "风量调到3档");
        assert_eq!(rounds.len(), 1);
        assert_eq!(rounds[0].tool_calls, vec![call]);
        assert_eq!(rounds[0].tool_results.len(), 1);
        assert_eq!(rounds[0].tool_results[0].name, "setFanSpeed");
        let past = voice_history(&messages[..3]);
        assert_eq!(past.len(), 3);
        assert_eq!(past[0].content, "上一轮");
        assert_eq!(past[2].tool_call_id.as_deref(), Some("c1"));
    }

    #[test]
    fn current_turn_parts_ignore_historical_rounds() {
        let old = ToolCall::new("old", "setAcTemperature", "{\"value\":28}");
        let current = ToolCall::new("cur", "setWindowPosition", "{\"value\":100}");
        let messages = vec![
            user("空调调到28度"),
            assistant_calls(vec![old]),
            tool(
                "old",
                "setAcTemperature",
                "{\"ok\":true,\"action\":\"setAcTemperature\"}",
            ),
            user("打开车窗"),
            assistant_calls(vec![current.clone()]),
            tool(
                "cur",
                "setWindowPosition",
                "{\"ok\":true,\"action\":\"setWindowPosition\"}",
            ),
            // 合并窗口把被取代 turn 的 T 追加到当前 user 之后（没有对应 A）。
            tool(
                "merged",
                "setFanSpeed",
                "{\"ok\":true,\"action\":\"setFanSpeed\"}",
            ),
        ];
        let (history, rounds) = request_parts(&messages[3..]);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].content, "打开车窗");
        assert_eq!(rounds.len(), 2);
        assert_eq!(rounds[0].tool_calls, vec![current]);
        assert!(rounds[1].tool_calls.is_empty());
        assert_eq!(rounds[1].tool_results[0].call_id, "merged");
    }

    #[test]
    fn merged_tail_result_is_attached_to_its_original_round() {
        let window = ToolCall::new(
            "c1",
            "setWindowPosition",
            "{\"target\":\"frontLeft\",\"value\":100}",
        );
        let ac = ToolCall::new(
            "c2",
            "setAcTemperature",
            "{\"function\":\"set\",\"value\":28}",
        );
        let messages = vec![
            user("打开车窗"),
            assistant_calls(vec![window.clone()]),
            // 合并窗口把被取代 turn 的真实结果追加到 U2 之后，
            // 而不是紧跟原来的 A(tool_calls)。
            user("空调调到28度"),
            tool("c1", "setWindowPosition", "{\"success\":true}"),
            assistant_calls(vec![ac.clone()]),
            tool("c2", "setAcTemperature", "{\"success\":true}"),
        ];
        let (_, rounds) = request_parts(&messages);
        assert_eq!(rounds.len(), 2);
        assert_eq!(rounds[0].tool_calls, vec![window]);
        assert_eq!(rounds[0].tool_results.len(), 1);
        assert_eq!(rounds[0].tool_results[0].call_id, "c1");
        assert_eq!(rounds[1].tool_calls, vec![ac]);
        assert_eq!(rounds[1].tool_results[0].call_id, "c2");
    }

    #[test]
    fn history_drops_noise_reject_pair() {
        let messages = vec![
            user("上一轮"),
            BaseMessage {
                role: "assistant".to_string(),
                content: json!("上一轮回答"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            user("真不错"),
            BaseMessage {
                role: "assistant".to_string(),
                content: json!(VOICE_REJECT_SENTINEL),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            user("打开车窗"),
        ];

        let history = voice_history(&messages[..messages.len() - 1]);
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].content, "上一轮");
        assert_eq!(history[1].content, "上一轮回答");
    }

    #[test]
    fn history_skips_reject_and_infers_tool_name() {
        let call = ToolCall::new("c1", "setWindowPosition", "{\"value\":100}");
        let messages = vec![
            user("打开车窗"),
            assistant_calls(vec![call]),
            BaseMessage {
                role: "tool".to_string(),
                content: json!("{\"ok\":true}"),
                name: None,
                tool_call_id: Some("c1".to_string()),
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            BaseMessage {
                role: "assistant".to_string(),
                content: json!(VOICE_REJECT_SENTINEL),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            user("下一句"),
        ];

        let history = voice_history(&messages[..messages.len() - 1]);
        assert_eq!(history.len(), 3);
        assert_eq!(history[2].role, "tool");
        assert_eq!(history[2].tool_name.as_deref(), Some("setWindowPosition"));
        assert!(history
            .iter()
            .all(|message| message.content != VOICE_REJECT_SENTINEL));
    }

    #[test]
    fn full_history_includes_assistant_and_tool_text() {
        let call = ToolCall::new(
            "c1",
            "setWindowPosition",
            "{\"target\":\"frontLeft\",\"value\":100}",
        );
        let messages = vec![
            user("打开车窗"),
            assistant_calls(vec![call]),
            tool("c1", "setWindowPosition", "{\"ok\":true}"),
            BaseMessage {
                role: "assistant".to_string(),
                content: json!("车窗已打开"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            user("空调调到28度"),
        ];

        let history = voice_history(&messages[..messages.len() - 1]);
        assert_eq!(history.len(), 4);
        assert_eq!(history[0].role, "user");
        assert_eq!(history[0].content, "打开车窗");
        assert_eq!(history[1].role, "assistant");
        assert!(history[1].content.contains("setWindowPosition"));
        assert_eq!(history[2].role, "tool");
        assert_eq!(history[2].tool_name.as_deref(), Some("setWindowPosition"));
        assert_eq!(history[3].role, "assistant");
        assert_eq!(history[3].content, "车窗已打开");
    }

    #[tokio::test]
    async fn audio_is_bound_to_one_turn_even_with_the_same_session() {
        let key = "voice-test-turn-registry";
        let context = Arc::new(VoiceTurnContext::new(
            key,
            "t1",
            "u1",
            "打开车窗",
            AudioSegment::new(vec![0; 320], 16_000, 1),
            Arc::new(NoopFc),
            3,
        ));
        let other = Arc::new(VoiceTurnContext::new(
            key,
            "t2",
            "u2",
            "关闭车窗",
            AudioSegment::new(vec![1; 320], 16_000, 1),
            Arc::new(NoopFc),
            3,
        ));
        let first = with_turn(context.clone(), async {
            tokio::task::yield_now().await;
            assert!(Arc::ptr_eq(
                &current_turn(key, "t1", "u1").unwrap(),
                &context
            ));
            assert!(current_turn(key, "t2", "u2").is_none());
            assert!(current_turn(key, "t1", "u2").is_none());
            assert_eq!(context.text_rounds.load(Ordering::Relaxed), 0);
        });
        let second = with_turn(other.clone(), async {
            tokio::task::yield_now().await;
            assert!(Arc::ptr_eq(&current_turn(key, "t2", "u2").unwrap(), &other));
            assert!(current_turn(key, "t1", "u1").is_none());
        });
        tokio::join!(first, second);
        assert!(current_turn(key, "t1", "u1").is_none());
        assert!(current_turn(key, "t2", "u2").is_none());
    }
}

#[cfg(test)]
mod voice_round_tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use serde_json::json;

    use super::*;
    use crate::duplexagent::voice::VoiceResult;
    use crate::models::tool_call::ToolCall;

    // 测试数据按历史、当前 U/A 和本批连续 T 排列，与 SessionEngine 的传参分界一致。
    async fn invoke_voice_round(
        voice: &VoiceTurnContext,
        messages: &[BaseMessage],
    ) -> Result<AssistantMessage, BaseError> {
        let user = messages.iter().rposition(|m| m.role == "user").unwrap();
        let batch = if messages.last().unwrap().role == "user" {
            user
        } else {
            messages.iter().rposition(|m| m.role != "tool").unwrap() + 1
        };
        let answer = if batch == user {
            generate_audio(voice, &messages[..user]).await?
        } else if let Some(text) = tool_answer(voice, &messages[batch..]) {
            AssistantMessage::new(&text)
        } else {
            propose_voice_round(
                voice,
                &messages[batch..],
                &messages[..user],
                &messages[user..batch],
                true,
            )
            .await?
        };
        if let Some(calls) = answer.tool_calls.as_ref().filter(|calls| !calls.is_empty()) {
            voice.notify_accept(calls);
        }
        Ok(answer)
    }

    struct ScriptedFc {
        audio: Mutex<Vec<FcOutcome>>,
        text: Mutex<Vec<FcOutcome>>,
        audio_requests: Mutex<Vec<AudioFcRequest>>,
        text_requests: Mutex<Vec<TextFcRequest>>,
        answer_after_tools: bool,
    }

    impl ScriptedFc {
        fn new(audio: Vec<FcOutcome>, text: Vec<FcOutcome>) -> Self {
            Self {
                audio: Mutex::new(audio),
                text: Mutex::new(text),
                audio_requests: Mutex::new(Vec::new()),
                text_requests: Mutex::new(Vec::new()),
                answer_after_tools: false,
            }
        }

        fn answering_after_tools(audio: Vec<FcOutcome>) -> Self {
            Self {
                audio: Mutex::new(audio),
                text: Mutex::new(Vec::new()),
                audio_requests: Mutex::new(Vec::new()),
                text_requests: Mutex::new(Vec::new()),
                answer_after_tools: true,
            }
        }
    }

    #[async_trait]
    impl AudioFcPort for ScriptedFc {
        fn answer_after_tools(&self) -> bool {
            self.answer_after_tools
        }

        async fn infer_audio(
            &self,
            request: AudioFcRequest,
            _sink: &dyn FcStreamSink,
        ) -> VoiceResult<FcOutcome> {
            self.audio_requests
                .lock()
                .expect("audio requests")
                .push(request);
            Ok(self.audio.lock().expect("audio").remove(0))
        }

        async fn infer_text(
            &self,
            request: TextFcRequest,
            _sink: &dyn FcStreamSink,
        ) -> VoiceResult<FcOutcome> {
            self.text_requests
                .lock()
                .expect("text requests")
                .push(request);
            Ok(self.text.lock().expect("text").remove(0))
        }
    }

    fn context(fc: Arc<ScriptedFc>, max_tool_rounds: usize) -> VoiceTurnContext {
        VoiceTurnContext::new(
            "s1",
            "t1",
            "u1",
            "打开车窗",
            AudioSegment::new(vec![0; 320], 16_000, 1),
            fc,
            max_tool_rounds,
        )
    }

    fn messages() -> Vec<BaseMessage> {
        vec![BaseMessage {
            role: "user".to_string(),
            content: json!("打开车窗"),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }]
    }

    #[tokio::test]
    async fn disabled_tools_go_straight_to_a_summary_and_cannot_repeat_a_call() {
        let fc = Arc::new(ScriptedFc::new(
            vec![],
            vec![FcOutcome::ToolCalls {
                calls: vec![ToolCall::new("discard", "setFanSpeed", "{}")],
            }],
        ));
        let voice = context(Arc::clone(&fc), 3);
        let batch = [tool_result(
            "fan",
            "setFanSpeed",
            r#"{"ok":false,"action":"setFanSpeed"}"#,
        )];
        let result = propose_voice_round(&voice, &batch, &[], &[], false)
            .await
            .unwrap();
        assert_eq!(result.content_str(), "暂时无法确认操作结果。");
        let requests = fc.text_requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].final_answer);
    }

    #[tokio::test]
    async fn invalid_tool_reply_retries_the_same_batch_without_tools_once() {
        let fc = Arc::new(ScriptedFc::new(
            vec![],
            vec![
                FcOutcome::Error {
                    reason: "malformed tool call".into(),
                },
                FcOutcome::Answer {
                    text: "已打开车窗".into(),
                },
            ],
        ));
        let voice = context(Arc::clone(&fc), 3);
        let output = invoke_voice_round(&voice, &messages_with_window_result())
            .await
            .unwrap();
        assert_eq!(output.content_str(), "已打开车窗");
        let requests = fc.text_requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(!requests[0].final_answer && requests[1].final_answer);
        assert_eq!(requests[0].rounds, requests[1].rounds);
    }

    #[tokio::test]
    async fn audio_then_text_rounds_and_final_answer_at_limit() {
        let window = ToolCall::new("c1", "setWindowPosition", "{\"value\":100}");
        let fan = ToolCall::new("c2", "setFanSpeed", "{\"value\":3}");
        let fc = Arc::new(ScriptedFc::new(
            vec![FcOutcome::ToolCalls {
                calls: vec![window.clone()],
            }],
            vec![
                FcOutcome::ToolCalls {
                    calls: vec![fan.clone()],
                },
                FcOutcome::Answer {
                    text: "已打开主驾车窗".to_string(),
                },
            ],
        ));
        let context = context(Arc::clone(&fc), 1);

        let first = invoke_voice_round(&context, &messages())
            .await
            .expect("first round");
        assert_eq!(first.tool_calls.as_ref().expect("tool calls").len(), 1);

        let second = invoke_voice_round(&context, &messages_with_window_result())
            .await
            .expect("second round");
        let calls = second.tool_calls.as_ref().expect("tool calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "setFanSpeed");

        let mut next = messages_with_window_result();
        next.push(assistant_tool_calls(vec![fan]));
        next.push(tool_result("c2", "setFanSpeed", "ok"));
        let final_answer = invoke_voice_round(&context, &next)
            .await
            .expect("final round");
        assert_eq!(final_answer.content_str(), "已打开主驾车窗");

        let requests = fc.text_requests.lock().expect("text requests");
        assert_eq!(requests.len(), 2);
        assert!(!requests[0].final_answer);
        assert!(requests[1].final_answer);
        assert_eq!(requests[1].rounds.len(), 2);
        assert_eq!(requests[1].rounds[1].tool_results[0].call_id, "c2");
    }

    struct RecordingListener {
        calls: Mutex<Vec<Vec<ToolCall>>>,
    }

    impl VoiceTurnListener for RecordingListener {
        fn on_tool_call(&self, _turn_id: &str, calls: &[ToolCall]) {
            self.calls.lock().expect("listener").push(calls.to_vec());
        }
    }

    #[tokio::test]
    async fn tool_accept_notifies_listener_once() {
        let first = ToolCall::new("c1", "setWindowPosition", "{\"value\":100}");
        let second = ToolCall::new("c2", "setFanSpeed", "{\"value\":3}");
        let fc = Arc::new(ScriptedFc::new(
            vec![FcOutcome::ToolCalls { calls: vec![first] }],
            vec![
                FcOutcome::ToolCalls {
                    calls: vec![second],
                },
                FcOutcome::Answer {
                    text: "已打开车窗".to_string(),
                },
            ],
        ));
        let listener = Arc::new(RecordingListener {
            calls: Mutex::new(Vec::new()),
        });
        let context = context(Arc::clone(&fc), 3).with_listener(listener.clone());

        let _ = invoke_voice_round(&context, &messages())
            .await
            .expect("audio round");
        let _ = invoke_voice_round(&context, &messages_with_window_result())
            .await
            .expect("text round");

        let calls = listener.calls.lock().expect("listener");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0][0].name, "setWindowPosition");
    }

    fn messages_with_window_result() -> Vec<BaseMessage> {
        vec![
            BaseMessage {
                role: "user".to_string(),
                content: json!("打开车窗"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            BaseMessage {
                role: "assistant".to_string(),
                content: json!(""),
                name: None,
                tool_call_id: None,
                tool_calls: Some(vec![ToolCall::new(
                    "c1",
                    "setWindowPosition",
                    "{\"value\":100}",
                )]),
                reasoning_content: None,
                metadata: None,
            },
            BaseMessage {
                role: "tool".to_string(),
                content: json!(
                    "{\"ok\":true,\"action\":\"setWindowPosition\",\"target\":\"frontLeft\",\"value\":\"100\"}"
                ),
                name: Some("setWindowPosition".to_string()),
                tool_call_id: Some("c1".to_string()),
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
        ]
    }

    #[tokio::test]
    async fn tool_round_force_finishes_without_text_fc() {
        let call = ToolCall::new("c1", "setWindowPosition", "{\"value\":100}");
        let fc = Arc::new(ScriptedFc::answering_after_tools(vec![
            FcOutcome::ToolCalls { calls: vec![call] },
        ]));
        let context = context(Arc::clone(&fc), 3);

        let first = invoke_voice_round(&context, &messages())
            .await
            .expect("audio round");
        assert_eq!(first.tool_calls.as_ref().expect("tool calls").len(), 1);

        let second = invoke_voice_round(&context, &messages_with_window_result())
            .await
            .expect("template round");
        assert_eq!(
            second.content_str(),
            "已执行：setWindowPosition(frontLeft=100)。"
        );
        assert_eq!(fc.text_requests.lock().expect("text requests").len(), 0);
    }

    fn assistant_answer(text: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".to_string(),
            content: json!(text),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn assistant_tool_calls(calls: Vec<ToolCall>) -> BaseMessage {
        BaseMessage {
            role: "assistant".to_string(),
            content: json!(""),
            name: None,
            tool_call_id: None,
            tool_calls: Some(calls),
            reasoning_content: None,
            metadata: None,
        }
    }

    fn tool_result(call_id: &str, name: &str, output: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".to_string(),
            content: json!(output),
            name: Some(name.to_string()),
            tool_call_id: Some(call_id.to_string()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[tokio::test]
    async fn audio_request_history_is_prior_turns_text_only() {
        let fc = Arc::new(ScriptedFc::new(
            vec![FcOutcome::Answer {
                text: "ok".to_string(),
            }],
            Vec::new(),
        ));
        let context = context(Arc::clone(&fc), 3);
        let messages = vec![
            BaseMessage {
                role: "user".to_string(),
                content: json!("上一轮"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            assistant_answer("上一轮回答"),
            BaseMessage {
                role: "user".to_string(),
                content: json!("打开车窗"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
        ];

        let _ = invoke_voice_round(&context, &messages)
            .await
            .expect("audio");

        let requests = fc.audio_requests.lock().expect("audio requests");
        assert_eq!(requests[0].history.len(), 2);
        assert_eq!(requests[0].history[0].role, "user");
        assert_eq!(requests[0].history[0].content, "上一轮");
        assert_eq!(requests[0].history[1].role, "assistant");
        assert_eq!(requests[0].history[1].content, "上一轮回答");
    }

    #[tokio::test]
    async fn text_request_history_has_prior_turns_and_current_user() {
        let call = ToolCall::new("c1", "setWindowPosition", "{\"value\":100}");
        let fc = Arc::new(ScriptedFc::new(
            vec![FcOutcome::ToolCalls {
                calls: vec![call.clone()],
            }],
            vec![FcOutcome::Answer {
                text: "ok".to_string(),
            }],
        ));
        let context = context(Arc::clone(&fc), 3);
        let messages = vec![
            BaseMessage {
                role: "user".to_string(),
                content: json!("上一轮"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            assistant_answer("上一轮回答"),
            BaseMessage {
                role: "user".to_string(),
                content: json!("打开车窗"),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            assistant_tool_calls(vec![call]),
            tool_result("c1", "setWindowPosition", "{\"ok\":true}"),
        ];

        let _ = invoke_voice_round(&context, &messages[..3])
            .await
            .expect("audio");
        let _ = invoke_voice_round(&context, &messages).await.expect("text");

        let requests = fc.text_requests.lock().expect("text requests");
        assert_eq!(requests[0].history.len(), 3);
        assert_eq!(requests[0].history[0].content, "上一轮");
        assert_eq!(requests[0].history[1].content, "上一轮回答");
        assert_eq!(requests[0].history[2].content, "打开车窗");
    }

    #[tokio::test]
    async fn merged_text_request_has_one_complete_result_message_in_engine_order() {
        let fc = Arc::new(ScriptedFc::new(
            vec![],
            vec![FcOutcome::Answer {
                text: "已完成".into(),
            }],
        ));
        let voice = context(Arc::clone(&fc), 3);
        let mut rows = messages();
        rows.push(assistant_tool_calls(vec![ToolCall::new(
            "fan",
            "setFanSpeed",
            "{}",
        )]));
        rows.push(tool_result("temperature", "setAcTemperature", "26"));
        rows.push(tool_result("fan", "setFanSpeed", "3"));
        invoke_voice_round(&voice, &rows).await.unwrap();
        let requests = fc.text_requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let rounds = &requests[0].rounds;
        assert_eq!(
            rounds.iter().filter(|r| !r.tool_results.is_empty()).count(),
            1
        );
        let batch = rounds.last().unwrap();
        assert!(batch.tool_calls.is_empty());
        assert_eq!(
            batch
                .tool_results
                .iter()
                .map(|r| r.call_id.as_str())
                .collect::<Vec<_>>(),
            ["temperature", "fan"]
        );
    }

    struct CallIds;

    impl VoiceToolResultSummarizer for CallIds {
        fn summarize(&self, results: &[VoiceToolResult]) -> Option<String> {
            Some(
                results
                    .iter()
                    .map(|r| r.call_id.as_str())
                    .collect::<Vec<_>>()
                    .join(","),
            )
        }
    }

    #[tokio::test]
    async fn late_tool_does_not_repeat_an_already_spoken_result() {
        let calls = vec![
            ToolCall::new("c1", "setWindowPosition", "{}"),
            ToolCall::new("c2", "setFanSpeed", "{}"),
        ];
        let fc = Arc::new(ScriptedFc::answering_after_tools(vec![
            FcOutcome::ToolCalls {
                calls: calls.clone(),
            },
        ]));
        let voice = context(Arc::clone(&fc), 3).with_summarizer(Arc::new(CallIds));
        let mut rows = messages();
        invoke_voice_round(&voice, &rows).await.unwrap();
        rows.push(assistant_tool_calls(calls));
        rows.push(tool_result("c1", "setWindowPosition", "ok"));
        let first = invoke_voice_round(&voice, &rows).await.unwrap();
        assert_eq!(first.content_str(), "c1");

        // 第一批已经播报，第二批只有风速回执。不能从同一句用户输入起重算。
        rows.push(assistant_answer("已打开车窗"));
        rows.push(tool_result("c2", "setFanSpeed", "ok"));
        let late = invoke_voice_round(&voice, &rows).await.unwrap();
        assert_eq!(late.content_str(), "c2");
        assert!(fc.text_requests.lock().unwrap().is_empty());
    }

    #[test]
    fn template_keeps_session_order_without_rebuilding_history() {
        let fc = Arc::new(ScriptedFc::answering_after_tools(Vec::new()));
        let voice = context(Arc::clone(&fc), 3).with_summarizer(Arc::new(CallIds));
        let batch = [
            tool_result("b", "setFanSpeed", "ok"),
            tool_result("a", "setWindowPosition", "ok"),
            tool_result("c", "setFanSpeed", "ok"),
        ];
        assert_eq!(tool_answer(&voice, &batch).as_deref(), Some("b,a,c"));
        assert!(fc.audio_requests.lock().unwrap().is_empty());
        assert!(fc.text_requests.lock().unwrap().is_empty());
    }

    #[test]
    fn template_with_unrecognized_output_does_not_call_the_model() {
        let fc = Arc::new(ScriptedFc::answering_after_tools(Vec::new()));
        let voice = context(Arc::clone(&fc), 3);
        let batch = [tool_result("a", "setFanSpeed", "unknown")];
        assert_eq!(
            tool_answer(&voice, &batch).as_deref(),
            Some("暂时无法确认操作结果。")
        );
        assert!(fc.text_requests.lock().unwrap().is_empty());
    }

    #[test]
    fn failed_actions_and_progress_never_turn_into_successful_speech() {
        let fc = Arc::new(ScriptedFc::answering_after_tools(Vec::new()));
        let voice = context(Arc::clone(&fc), 3);
        let failed = tool_result(
            "a",
            "setFanSpeed",
            r#"{"action":"setFanSpeed","ok":false,"value":6}"#,
        );
        let nested = tool_result(
            "b",
            "setFanSpeed",
            r#"{"error":"timeout","result":{"action":"setFanSpeed"}}"#,
        );
        assert_eq!(
            tool_answer(&voice, &[failed, nested]).as_deref(),
            Some("暂时无法确认操作结果。")
        );
        assert_eq!(tool_answer(&voice, &[]).as_deref(), Some(""));
        assert_eq!(
            fallback_answer(None).content_str(),
            "暂时无法确认操作结果。"
        );
        assert!(fc.text_requests.lock().unwrap().is_empty());
    }

    struct FixedSummarizer;

    impl VoiceToolResultSummarizer for FixedSummarizer {
        fn summarize(&self, _results: &[VoiceToolResult]) -> Option<String> {
            Some("主驾车窗全开。".to_string())
        }
    }

    #[tokio::test]
    async fn tool_round_uses_host_summarizer_answer() {
        let call = ToolCall::new("c1", "setWindowPosition", "{\"value\":100}");
        let fc = Arc::new(ScriptedFc::answering_after_tools(vec![
            FcOutcome::ToolCalls { calls: vec![call] },
        ]));
        let context = context(Arc::clone(&fc), 3).with_summarizer(Arc::new(FixedSummarizer));

        let first = invoke_voice_round(&context, &messages())
            .await
            .expect("audio round");
        assert_eq!(first.tool_calls.as_ref().expect("tool calls").len(), 1);

        let second = invoke_voice_round(&context, &messages_with_window_result())
            .await
            .expect("template round");
        assert_eq!(second.content_str(), "主驾车窗全开。");
        assert_eq!(fc.text_requests.lock().expect("text requests").len(), 0);
    }

    #[tokio::test]
    async fn audio_reject_returns_sentinel() {
        let fc = Arc::new(ScriptedFc::new(
            vec![FcOutcome::Reject {
                reason: "noise".to_string(),
            }],
            Vec::new(),
        ));
        let context = context(fc, 3);
        let message = invoke_voice_round(&context, &messages())
            .await
            .expect("reject");
        assert_eq!(message.content_str(), VOICE_REJECT_SENTINEL);
    }
}
