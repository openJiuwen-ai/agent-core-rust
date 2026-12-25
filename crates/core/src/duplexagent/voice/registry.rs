//! 首轮音频和转写绑定在当前调用上，控制器启动任务前将它们交给对应轮次。
//! 后台工具交接仅能读取会话的文本 FC 配置，不会取走其他轮次的音频。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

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
    model_calls: AtomicUsize,
    /// FC 首次 accept（工具调用）只通知宿主一次，用于打断旧 TTS。
    accepted: AtomicBool,
    answer_handed_off: AtomicBool,
    listener: Option<Arc<dyn VoiceTurnListener>>,
    summarizer: Option<Arc<dyn VoiceToolResultSummarizer>>,
    /// 没有音频的 handoff/文本 turn：首轮直接走文本 FC，而不是音频 FC。
    text_first: bool,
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
            model_calls: AtomicUsize::new(0),
            accepted: AtomicBool::new(false),
            answer_handed_off: AtomicBool::new(false),
            listener: None,
            summarizer: None,
            text_first: false,
        }
    }

    /// 给 controller 的 background_delegation_handoff 文本 turn 用的上下文：
    /// 没有音频，第一轮直接请求文本 FC。
    pub fn text_only(session_id: impl Into<String>, session: &VoiceSessionContext) -> Self {
        let session_id = session_id.into();
        Self {
            turn_id: format!("{session_id}#handoff"),
            utterance_id: String::new(),
            transcript: String::new(),
            audio: AudioSegment::new(Vec::new(), 16_000, 1),
            fc: Arc::clone(&session.fc),
            max_tool_rounds: session.max_tool_rounds,
            session_id,
            model_calls: AtomicUsize::new(0),
            accepted: AtomicBool::new(false),
            answer_handed_off: AtomicBool::new(false),
            listener: session.listener.clone(),
            summarizer: session.summarizer.clone(),
            text_first: true,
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

    /// 已提交的工具继续运行，汇总和播报归已被接受的新轮次。
    pub(crate) fn hand_off_answer(&self) {
        self.answer_handed_off.store(true, Ordering::Release);
    }

    pub(crate) fn answer_handed_off(&self) -> bool {
        self.answer_handed_off.load(Ordering::Acquire)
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

    /// 返回本次模型调用序号：0 = 首段音频 FC；1..=max = 文本工具轮；
    /// `> max` = 不挂 tools 的收尾轮。
    pub fn next_model_call(&self) -> usize {
        self.model_calls.fetch_add(1, Ordering::SeqCst)
    }
}

/// 一个 voice session 的 FC 兜底上下文：没有 per-turn 上下文时（例如
/// controller 的 background_delegation_handoff 文本轮），仍用同一个 FC 模型。
#[derive(Clone)]
pub struct VoiceSessionContext {
    pub fc: Arc<dyn AudioFcPort>,
    pub max_tool_rounds: usize,
    pub listener: Option<Arc<dyn VoiceTurnListener>>,
    pub summarizer: Option<Arc<dyn VoiceToolResultSummarizer>>,
}

static SESSIONS: OnceLock<Mutex<HashMap<String, Arc<VoiceSessionContext>>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<String, Arc<VoiceSessionContext>>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 绑定后台工具交接使用的文本 FC。音频和转写只保留在单次调用内。
pub(crate) fn register_session(id: &str, session: &Arc<VoiceSessionContext>) {
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.to_owned(), session.clone());
}

pub(crate) fn get_session(id: &str) -> Option<Arc<VoiceSessionContext>> {
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .cloned()
}

pub(crate) fn clear_session(id: &str, session: &Arc<VoiceSessionContext>) {
    let mut entries = sessions().lock().unwrap_or_else(|e| e.into_inner());
    if entries
        .get(id)
        .is_some_and(|active| Arc::ptr_eq(active, session))
    {
        entries.remove(id);
    }
}

tokio::task_local! {
    static CURRENT_TURN: Arc<VoiceTurnContext>;
}

/// 控制器在创建后台任务之前取得本轮音频，取消或异常时由任务作用域自动释放。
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

/// 把 ReactLoop 的 messages 拆成跨 turn user 历史 + 当前 turn 工具轮。
///
/// - 只保留 user 消息作为历史，避免旧 assistant 播报被当成事实重播；
/// - 每个带 `tool_calls` 的 assistant 消息开启一轮，后续 tool 消息归入该轮；
/// - 当前轮 transcript 也包含在历史中（文本 FC 需要它）。
pub fn request_parts(messages: &[BaseMessage]) -> (Vec<VoiceHistoryMessage>, Vec<TextFcRound>) {
    let mut history = Vec::new();
    let mut rounds = Vec::new();
    let mut current: Option<TextFcRound> = None;

    for message in messages {
        match message.role.as_str() {
            "user" => {
                flush_round(&mut current, &mut rounds);
                history.push(VoiceHistoryMessage {
                    role: "user".to_string(),
                    content: message.content_str(),
                    tool_call_id: None,
                    tool_name: None,
                });
            }
            "assistant" => {
                let calls = message.tool_calls.clone().unwrap_or_default();
                if !calls.is_empty() {
                    flush_round(&mut current, &mut rounds);
                    current = Some(TextFcRound {
                        tool_calls: calls,
                        tool_results: Vec::new(),
                    });
                }
            }
            "tool" => {
                let call_id = message.tool_call_id.clone().unwrap_or_default();
                let result = VoiceToolResult {
                    call_id: call_id.clone(),
                    name: message.name.clone().unwrap_or_default(),
                    output: message.content_str(),
                };
                let belongs_to_current = current.as_ref().is_some_and(|round| {
                    call_id.is_empty()
                        || round
                            .tool_calls
                            .iter()
                            .any(|call| call.id.as_deref() == Some(call_id.as_str()))
                });
                if belongs_to_current {
                    if let Some(round) = current.as_mut() {
                        attach_result(round, result);
                    }
                } else {
                    // 先按消息顺序收口当前轮，避免孤立结果排到当前轮前面。
                    flush_round(&mut current, &mut rounds);
                    if let Some(round) = rounds.iter_mut().rev().find(|round| {
                        !call_id.is_empty()
                            && round
                                .tool_calls
                                .iter()
                                .any(|call| call.id.as_deref() == Some(call_id.as_str()))
                    }) {
                        // 合并窗口会把被取代 turn 的真实结果追加到消息队尾；
                        // 按 call id 归回它原来的工具轮，保证摘要能看到全部结果。
                        attach_result(round, result);
                    } else {
                        // 找不到原始调用（孤立 tool 消息）：单独成轮，供摘要使用。
                        let mut round = TextFcRound {
                            tool_calls: Vec::new(),
                            tool_results: Vec::new(),
                        };
                        attach_result(&mut round, result);
                        rounds.push(round);
                    }
                }
            }
            _ => {}
        }
    }
    flush_round(&mut current, &mut rounds);
    (history, rounds)
}

/// 只构造当前 turn 的 parts：从最后一条与 transcript 匹配的 user 消息开始。
///
/// 历史 turn 的 user 请求会把旧指令重新暴露给文本 FC，模型可能重复执行/重复
/// 播报；当前 turn 的文本轮只需要本轮请求 + 本轮/合并进来的工具结果。
fn current_turn_start(messages: &[BaseMessage], transcript: &str) -> usize {
    messages
        .iter()
        .rposition(|message| {
            message.role == "user"
                && (transcript.trim().is_empty()
                    || message.content_str().trim() == transcript.trim())
        })
        .or_else(|| messages.iter().rposition(|message| message.role == "user"))
        .unwrap_or(0)
}

/// 当前 turn 之前的完整对话历史：user 用 ASR 文本，assistant 带答案/compact
/// tool call 文本，tool 用工具返回文本；当前 turn 的 audio 只出现在首轮请求。
pub fn history_before_current_turn(
    messages: &[BaseMessage],
    transcript: &str,
) -> Vec<VoiceHistoryMessage> {
    let start = current_turn_start(messages, transcript);
    let mut history = Vec::new();
    let mut tool_names: HashMap<String, String> = HashMap::new();
    let mut index = 0;
    while index < start {
        let message = &messages[index];
        match message.role.as_str() {
            "user" => {
                let next_is_reject = messages.get(index + 1).is_some_and(|next| {
                    next.role == "assistant" && next.content_str().trim() == VOICE_REJECT_SENTINEL
                });
                if next_is_reject {
                    // 噪声 reject turn 不进入 FC 历史；连同它的 user 一起去掉，
                    // 保持历史是完整的 U-A-T 序列。
                    index += 2;
                    continue;
                }
                history.push(VoiceHistoryMessage {
                    role: "user".to_string(),
                    content: message.content_str(),
                    tool_call_id: None,
                    tool_name: None,
                });
            }
            "assistant" => {
                let calls = message.tool_calls.clone().unwrap_or_default();
                if !calls.is_empty() {
                    for call in &calls {
                        if let Some(id) = &call.id {
                            tool_names.insert(id.clone(), call.name.clone());
                        }
                    }
                    history.push(VoiceHistoryMessage {
                        role: "assistant".to_string(),
                        content: format_compact_tool_calls(&calls),
                        tool_call_id: None,
                        tool_name: None,
                    });
                } else if message.content_str().trim() == VOICE_REJECT_SENTINEL {
                    // reject 不是一次真正的 assistant 回答，不进 FC 历史。
                } else if !message.content_str().trim().is_empty() {
                    history.push(VoiceHistoryMessage {
                        role: "assistant".to_string(),
                        content: message.content_str(),
                        tool_call_id: None,
                        tool_name: None,
                    });
                }
            }
            "tool" => {
                let call_id = message.tool_call_id.clone();
                let tool_name = message
                    .name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
                    .or_else(|| call_id.as_ref().and_then(|id| tool_names.get(id).cloned()))
                    .or_else(|| tool_name_from_output(&message.content_str()));
                history.push(VoiceHistoryMessage {
                    role: "tool".to_string(),
                    content: message.content_str(),
                    tool_call_id: call_id,
                    tool_name,
                });
            }
            _ => {}
        }
        index += 1;
    }
    history
}

fn format_compact_tool_calls(calls: &[ToolCall]) -> String {
    calls
        .iter()
        .map(|call| {
            let args = compact_arguments(&call.arguments);
            format!("<tool_call>{}({args})</tool_call>", call.name)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn compact_arguments(raw: &str) -> String {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return raw.trim().to_string();
    };
    map.iter()
        .map(|(key, value)| format!("{key}={}", compact_value(value)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn compact_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// 提取当前转写对应的用户消息和工具轮次，排除之前轮次的工具调用。
pub fn request_parts_for_turn(
    messages: &[BaseMessage],
    transcript: &str,
) -> (Vec<VoiceHistoryMessage>, Vec<TextFcRound>) {
    let start = current_turn_start(messages, transcript);
    request_parts(&messages[start..])
}

fn tool_name_from_output(output: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(output).ok()?;
    value
        .get("action")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

fn attach_result(round: &mut TextFcRound, mut result: VoiceToolResult) {
    if result.name.trim().is_empty() {
        if let Some(call) = round
            .tool_calls
            .iter()
            .find(|call| call.id.as_deref() == Some(result.call_id.as_str()))
        {
            result.name = call.name.clone();
        }
    }
    if result.name.trim().is_empty() {
        result.name = tool_name_from_output(&result.output).unwrap_or_default();
    }
    round.tool_results.push(result);
}

fn flush_round(current: &mut Option<TextFcRound>, rounds: &mut Vec<TextFcRound>) {
    if let Some(round) = current.take() {
        rounds.push(round);
    }
}

struct VoiceFcNullSink;

impl FcStreamSink for VoiceFcNullSink {}

/// ReactLoop 的 voice 模型调用：首轮音频 FC，后续轮同一 loop 的文本 FC。
/// `text_first` 上下文（handoff 文本轮）直接走文本 FC。
pub(crate) async fn invoke_voice_round(
    voice: &VoiceTurnContext,
    messages: &[BaseMessage],
) -> Result<AssistantMessage, BaseError> {
    let answer = propose_voice_round(voice, messages).await?;
    if let Some(calls) = answer.tool_calls.as_ref().filter(|calls| !calls.is_empty()) {
        voice.notify_accept(calls);
    }
    Ok(answer)
}

/// 与匹配器并发时先生成候选，待会话循环提交执行计划后再通知宿主。
pub(crate) async fn propose_voice_round(
    voice: &VoiceTurnContext,
    messages: &[BaseMessage],
) -> Result<AssistantMessage, BaseError> {
    let call = voice.next_model_call();
    if voice.text_first {
        return invoke_text_round(voice, messages, false).await;
    }
    if call == 0 {
        let request = AudioFcRequest {
            session_id: voice.session_id.clone(),
            utterance_id: voice.utterance_id.clone(),
            transcript: voice.transcript.clone(),
            audio: voice.audio.clone(),
            format: AudioFormat::Wav,
            history: history_before_current_turn(messages, &voice.transcript),
            merged_tool_results: Vec::new(),
            prompt_version: "v1".to_string(),
        };
        let outcome = voice.fc.infer_audio(request, &VoiceFcNullSink).await?;
        return outcome_to_message(outcome);
    }
    invoke_text_round(voice, messages, call > voice.max_tool_rounds).await
}

async fn invoke_text_round(
    voice: &VoiceTurnContext,
    messages: &[BaseMessage],
    final_answer: bool,
) -> Result<AssistantMessage, BaseError> {
    // voice turn / handoff 文本轮都只回灌当前请求；text_first 没有 ASR
    // transcript 时回退到最后一条 user 消息。旧 turn 的结果由合并窗口或
    // Android 播报兜底拼接，不能把整个历史工具轮再喂给 FC。
    let (current_history, rounds) = request_parts_for_turn(messages, &voice.transcript);
    let mut history = history_before_current_turn(messages, &voice.transcript);
    history.extend(current_history);
    let final_fallback = summarize_tool_results(&rounds);
    if voice.fc.answer_after_tools() {
        let results = rounds
            .iter()
            .flat_map(|round| round.tool_results.iter().cloned())
            .collect::<Vec<_>>();
        if !results.is_empty() {
            if let Some(summary) = voice
                .summarizer
                .as_ref()
                .and_then(|host| host.summarize(&results))
                .filter(|text| !text.trim().is_empty())
            {
                return Ok(AssistantMessage::new(&summary));
            }
        }
        if let Some(text) = &final_fallback {
            return Ok(AssistantMessage::new(text));
        }
    }
    let request = TextFcRequest {
        session_id: voice.session_id.clone(),
        turn_id: voice.turn_id.clone(),
        history: history.clone(),
        rounds: rounds.clone(),
        final_answer,
    };
    let outcome = voice.fc.infer_text(request, &VoiceFcNullSink).await?;
    let outcome = match outcome {
        FcOutcome::Error { reason } => {
            log::warn!("[voice-fc] text round failed: {reason}");
            if !final_answer {
                // 正常工具轮解析失败（例如模型回退成畸形 <tool_call>）：
                // 用 final 的干净摘要请求再试一次，避免整轮只能报错。
                return Ok(summary_answer(voice, history, rounds, final_fallback).await);
            }
            return Ok(fallback_answer(final_fallback));
        }
        FcOutcome::ToolCalls { calls } => {
            if final_answer {
                // 收尾轮仍回 tool call：用已执行结果拼一句确定性中文兜底。
                return Ok(fallback_answer(final_fallback));
            }
            FcOutcome::ToolCalls { calls }
        }
        other => other,
    };
    outcome_to_message(outcome)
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

async fn summary_answer(
    voice: &VoiceTurnContext,
    history: Vec<VoiceHistoryMessage>,
    rounds: Vec<TextFcRound>,
    fallback: Option<String>,
) -> AssistantMessage {
    let request = TextFcRequest {
        session_id: voice.session_id.clone(),
        turn_id: voice.turn_id.clone(),
        history,
        rounds,
        final_answer: true,
    };
    match voice.fc.infer_text(request, &VoiceFcNullSink).await {
        Ok(FcOutcome::Answer { text }) if !text.trim().is_empty() => AssistantMessage::new(&text),
        Ok(other) => {
            log::warn!("[voice-fc] summary request returned {other:?}");
            fallback_answer(fallback)
        }
        Err(error) => {
            log::warn!("[voice-fc] summary request failed: {}", error.message());
            fallback_answer(fallback)
        }
    }
}

fn fallback_answer(fallback: Option<String>) -> AssistantMessage {
    AssistantMessage::new(fallback.as_deref().unwrap_or("操作已执行，请再说一次。"))
}

fn summarize_tool_results(rounds: &[TextFcRound]) -> Option<String> {
    let mut actions = Vec::new();
    for result in rounds.iter().flat_map(|round| round.tool_results.iter()) {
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
        let past = history_before_current_turn(&messages, "风量调到3档");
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
        let (history, rounds) = request_parts_for_turn(&messages, "打开车窗");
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
    fn session_fc_registry_roundtrip() {
        let key = "voice-test-session-registry";
        let fc: Arc<dyn AudioFcPort> = Arc::new(NoopFc);
        let first = Arc::new(VoiceSessionContext {
            fc,
            max_tool_rounds: 2,
            listener: None,
            summarizer: None,
        });
        let second = Arc::new((*first).clone());
        register_session(key, &first);
        register_session(key, &second);
        clear_session(key, &first);
        assert!(Arc::ptr_eq(&get_session(key).unwrap(), &second));
        clear_session(key, &second);
        assert!(get_session(key).is_none());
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

        let history = history_before_current_turn(&messages, "打开车窗");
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

        let history = history_before_current_turn(&messages, "下一句");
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

        let history = history_before_current_turn(&messages, "空调调到28度");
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
            assert_eq!(context.next_model_call(), 0);
            assert_eq!(context.next_model_call(), 1);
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

        let second = invoke_voice_round(&context, &messages())
            .await
            .expect("second round");
        let calls = second.tool_calls.as_ref().expect("tool calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "setFanSpeed");

        let final_answer = invoke_voice_round(&context, &messages())
            .await
            .expect("final round");
        assert_eq!(final_answer.content_str(), "已打开主驾车窗");

        let requests = fc.text_requests.lock().expect("text requests");
        assert_eq!(requests.len(), 2);
        assert!(!requests[0].final_answer);
        assert!(requests[1].final_answer);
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
        let _ = invoke_voice_round(&context, &messages())
            .await
            .expect("text round");

        let calls = listener.calls.lock().expect("listener");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0][0].name, "setWindowPosition");
    }

    #[tokio::test]
    async fn text_only_context_uses_text_fc() {
        let fc = Arc::new(ScriptedFc::new(
            Vec::new(),
            vec![FcOutcome::Answer {
                text: "已调到28度".to_string(),
            }],
        ));
        let session = VoiceSessionContext {
            fc: fc.clone(),
            max_tool_rounds: 3,
            listener: None,
            summarizer: None,
        };
        let context = VoiceTurnContext::text_only("s1", &session);

        let message = invoke_voice_round(&context, &messages())
            .await
            .expect("text round");
        assert_eq!(message.content_str(), "已调到28度");
        assert_eq!(fc.text_requests.lock().expect("text requests").len(), 1);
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

        let _ = invoke_voice_round(&context, &messages)
            .await
            .expect("audio");
        let _ = invoke_voice_round(&context, &messages).await.expect("text");

        let requests = fc.text_requests.lock().expect("text requests");
        assert_eq!(requests[0].history.len(), 3);
        assert_eq!(requests[0].history[0].content, "上一轮");
        assert_eq!(requests[0].history[1].content, "上一轮回答");
        assert_eq!(requests[0].history[2].content, "打开车窗");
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
