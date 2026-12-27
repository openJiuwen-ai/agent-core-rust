//! OpenAI 兼容 `/v1/chat/completions` 的 HTTP/SSE `AudioFcPort` 实现。
//!
//! 该后端的能力边界：
//! - 音频必须是完整 WAV/MP3 容器，放在 `input_audio` 里，不能流式上行；
//! - 输出可以是普通文本，也可以是紧凑的
//!   `<tool_call>name(arg=value, ...)</tool_call>`，不是标准 `tool_calls`；
//! - 该后端在 `stream: true` 时只返回空 `tool_calls` stub（name/arguments
//!   为空），因此固定走非流式 JSON；SSE 解析仅用于兼容忽略 `stream:false`
//!   的部署；
//! - 工具结果第二轮只送纯文本，不带 tools、不带音频。
//!
//! 本实现只负责传输和消息编排，不包含任何业务工具、模型名或 prompt：
//! 这些都由宿主通过 [`HttpAudioFcConfig`] 提供；工具调用语义由
//! [`crate::duplexagent::voice::parser`] 解析。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use futures::StreamExt;
use serde_json::{json, Map, Value};

use crate::common::exception::{build_error, StatusCode};
#[cfg(test)]
use crate::duplexagent::voice::TextFcRound;
use crate::duplexagent::voice::{
    contains_compact_tool_call, CompactToolCallConfig, CompactToolCallParser,
};
use crate::duplexagent::voice::{
    AudioFcPort, AudioFcRequest, AudioFormat, AudioSegment, FcOutcome, FcStreamSink, TextFcRequest,
    VoiceHistoryMessage, VoiceResult, VoiceToolResult,
};
use crate::models::tool_call::ToolCall;

const DEFAULT_TIMEOUT_MS: u64 = 90_000;

/// 收尾摘要轮的通用 system prompt；宿主可通过
/// [`HttpAudioFcConfig::final_answer_system_prompt`] 覆盖。
const DEFAULT_FINAL_ANSWER_SYSTEM_PROMPT: &str = "你是车载语音助手。所有工具调用已经结束，请根据工具返回用一句简洁中文播报执行结果；只输出自然语言，禁止输出 <tool_call>、Markdown 或 JSON。";

/// OpenAI 兼容音频 FC 连接配置。
#[derive(Clone)]
pub struct HttpAudioFcConfig {
    /// 完整 `/v1/chat/completions` 地址。
    pub endpoint: String,
    /// Bearer token；为空时不发送 Authorization。
    pub api_key: String,
    /// 模型名。
    pub model: String,
    /// 第一段（音频/文本工具调用）的 system prompt；由宿主提供。
    pub system_prompt: String,
    /// 采样温度，工具调用场景建议 0。
    pub temperature: f32,
    /// HTTP 超时（毫秒）。
    pub timeout_ms: u64,
    /// 可选输出上限。
    pub max_tokens: Option<u32>,
    /// OpenAI 兼容 `tools` schema；由宿主注入。紧凑 FC 后端仍可能只把
    /// 工具定义用于提示，实际输出走 `<tool_call>` 文本。
    pub tools: Option<Value>,
    /// 紧凑工具调用解析配置；业务工具名/参数别名由宿主注入。
    pub tool_call_config: CompactToolCallConfig,
    /// 调试用：把最近一次请求的 WAV 写入该路径；生产留空。
    pub debug_audio_path: Option<String>,
    /// 第一段用户文本的前缀；由宿主注入（例如音源位置），为空时不添加。
    /// 前缀与当前转写之间用换行分隔。
    pub user_text_prefix: String,
    /// 收尾摘要轮的 system prompt；由宿主提供（例如 demo 的合并播报规则）。
    /// 为空时使用内置的通用播报提示。
    pub final_answer_system_prompt: String,
    /// 第一段（音频/文本兜底）是否携带历史。该 compact FC 模型在带历史时
    /// 容易重复历史动作/查询，端侧 demo 默认关闭；第二段回答不受影响。
    pub include_history_in_audio: bool,
    /// 工具执行后是否直接收尾：不再请求后续文本 FC，由播报层按模板播报。
    /// 宿主（demo）用它将普通工具调用从 ReAct 多轮收敛为一次执行 + 固定话术。
    pub answer_after_tools: bool,
    /// 音频 FC 没有返回工具调用时，是否用同一轮 ASR 文本再请求一次 FC。
    /// 端侧 demo 用来兜底音频质量/回声导致的误拒或“暂不支持”回答；只有
    /// 文本重试拿到 ToolCalls 才覆盖原结果。默认关闭。
    pub text_fallback_on_audio_reject: bool,
}

impl std::fmt::Debug for HttpAudioFcConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpAudioFcConfig")
            .field("model", &self.model)
            .field("timeout_ms", &self.timeout_ms)
            .field("include_history_in_audio", &self.include_history_in_audio)
            .finish_non_exhaustive()
    }
}

impl HttpAudioFcConfig {
    /// 用地址、key、模型名和 system prompt 构造配置。
    pub fn new(
        endpoint: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        system_prompt: impl Into<String>,
    ) -> Self {
        Self {
            endpoint: endpoint.into(),
            api_key: api_key.into(),
            model: model.into(),
            system_prompt: system_prompt.into(),
            temperature: 0.0,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            max_tokens: None,
            tools: None,
            tool_call_config: CompactToolCallConfig::default(),
            debug_audio_path: None,
            final_answer_system_prompt: String::new(),
            user_text_prefix: String::new(),
            include_history_in_audio: true,
            answer_after_tools: false,
            text_fallback_on_audio_reject: false,
        }
    }

    /// 覆盖 system prompt。
    pub fn with_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.system_prompt = prompt.into();
        self
    }

    /// 覆盖模型名。
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = model.into();
        self
    }

    /// 覆盖紧凑工具调用解析配置。
    pub fn with_tool_call_config(mut self, config: CompactToolCallConfig) -> Self {
        self.tool_call_config = config;
        self
    }

    /// 注入 OpenAI `tools` schema。
    pub fn with_tools(mut self, tools: Value) -> Self {
        self.tools = Some(tools);
        self
    }

    /// 覆盖收尾摘要轮的 system prompt（由宿主提供播报策略）。
    pub fn with_final_answer_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.final_answer_system_prompt = prompt.into();
        self
    }

    /// 工具执行后直接收尾，不再请求后续文本 FC。
    pub fn with_answer_after_tools(mut self, enabled: bool) -> Self {
        self.answer_after_tools = enabled;
        self
    }
}

/// OpenAI 兼容音频 FC 的 HTTP/SSE 客户端。
pub struct HttpAudioFcClient {
    client: reqwest::Client,
    config: HttpAudioFcConfig,
    parser: CompactToolCallParser,
}

impl HttpAudioFcClient {
    /// 创建客户端；`endpoint`、`model`、`system_prompt` 为空时返回错误。
    pub fn new(config: HttpAudioFcConfig) -> VoiceResult<Self> {
        if config.endpoint.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "audio FC endpoint is required",
            ));
        }
        if config.model.trim().is_empty() {
            return Err(build_error(StatusCode::Error, "audio FC model is required"));
        }
        if config.system_prompt.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "audio FC system_prompt is required",
            ));
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_millis(config.timeout_ms.max(1)))
            .build()
            .map_err(|error| {
                build_error(
                    StatusCode::Error,
                    format!("build audio FC http client failed: {error}"),
                )
            })?;
        let parser = CompactToolCallParser::new(config.tool_call_config.clone());
        Ok(Self {
            client,
            config,
            parser,
        })
    }

    fn system_prompt(&self) -> &str {
        &self.config.system_prompt
    }

    /// 在第一段用户文本前追加宿主注入的上下文前缀（如音源位置）。
    fn with_user_prefix(&self, text: &str) -> String {
        let prefix = self.config.user_text_prefix.trim();
        if prefix.is_empty() {
            text.to_string()
        } else {
            format!("{prefix}\n{text}")
        }
    }

    fn base_payload(&self) -> Map<String, Value> {
        let mut payload = Map::new();
        payload.insert(
            "model".to_string(),
            Value::String(self.config.model.clone()),
        );
        payload.insert("temperature".to_string(), json!(self.config.temperature));
        // 该后端流式模式下只回空 tool_calls stub，必须走非流式 JSON
        // 才能拿到完整的 compact `<tool_call>` 文本。
        payload.insert("stream".to_string(), Value::Bool(false));
        if let Some(max_tokens) = self.config.max_tokens {
            payload.insert("max_tokens".to_string(), json!(max_tokens));
        }
        payload
    }

    /// 仅第一段（工具调用）携带 tools；第二段播报不应再诱导模型输出工具调用。
    fn attach_tools(&self, mut payload: Map<String, Value>) -> Map<String, Value> {
        if let Some(tools) = &self.config.tools {
            payload.insert("tools".to_string(), tools.clone());
            payload.insert("tool_choice".to_string(), json!("auto"));
        }
        payload
    }

    /// 第一轮：system + 文本历史 + 当前轮文本/音频。
    fn audio_payload(&self, request: &AudioFcRequest) -> VoiceResult<Value> {
        if request.format != AudioFormat::Wav {
            return Err(build_error(
                StatusCode::Error,
                format!(
                    "audio FC segment is PCM16; only wav is supported, got {}",
                    request.format.as_str()
                ),
            ));
        }
        let mut messages = vec![json!({
            "role": "system",
            "content": self.system_prompt(),
        })];
        if self.config.include_history_in_audio {
            push_history(&mut messages, &request.history);
        }
        push_merged_tool_results(&mut messages, &request.merged_tool_results);

        let audio = encode_wav(&request.audio);
        let encoded = base64::engine::general_purpose::STANDARD.encode(audio);
        let instruction = if request.transcript.trim().is_empty() {
            "根据这段音频，输出对应的工具调用；如果不属于当前工具范围，请输出 reject。"
        } else {
            request.transcript.trim()
        };
        let instruction = self.with_user_prefix(instruction);
        messages.push(json!({
            "role": "user",
            "content": [
                {"type": "text", "text": instruction},
                {
                    "type": "input_audio",
                    "input_audio": {"data": encoded, "format": "wav"},
                },
            ],
        }));

        let mut payload = self.attach_tools(self.base_payload());
        payload.insert("messages".to_string(), Value::Array(messages));
        Ok(Value::Object(payload))
    }

    /// 第二轮及后续工具轮：同一 system prompt、继续携带 tools。
    /// `final_answer` 是达到轮次上限后的收尾轮：用一份轻量的“用户请求 + 工具返回”
    /// 请求强制播报，不再携带 assistant tool-call 模式，避免模型继续续写工具调用。
    fn text_payload(&self, request: &TextFcRequest) -> Value {
        if request.final_answer {
            let last_user = request
                .history
                .iter()
                .rev()
                .find(|message| message.role == "user")
                .map(|message| message.content.clone())
                .unwrap_or_default();
            let results = request
                .rounds
                .iter()
                .flat_map(|round| round.tool_results.iter())
                .map(|result| json!({"name": result.name, "output": result.output}))
                .collect::<Vec<_>>();
            let system = if self.config.final_answer_system_prompt.trim().is_empty() {
                DEFAULT_FINAL_ANSWER_SYSTEM_PROMPT
            } else {
                self.config.final_answer_system_prompt.trim()
            };
            let messages = vec![
                json!({
                    "role": "system",
                    "content": system,
                }),
                json!({
                    "role": "user",
                    "content": format!(
                        "用户请求：{}\n工具返回：{}\n请用一句简洁中文播报本次执行结果，禁止输出 <tool_call>。",
                        last_user,
                        json!(results)
                    ),
                }),
            ];
            let mut payload = self.base_payload();
            payload.insert("messages".to_string(), Value::Array(messages));
            return Value::Object(payload);
        }

        let mut messages = vec![json!({
            "role": "system",
            "content": self.system_prompt(),
        })];
        push_history(&mut messages, &request.history);
        for round in &request.rounds {
            if !round.tool_calls.is_empty() {
                messages.push(json!({
                    "role": "assistant",
                    "content": format_tool_calls(&round.tool_calls),
                }));
            }
            if !round.tool_results.is_empty() {
                messages.push(json!({
                    "role": "user",
                    "content": format_tool_results(&round.tool_results),
                }));
            }
        }

        let mut payload = self.attach_tools(self.base_payload());
        payload.insert("messages".to_string(), Value::Array(messages));
        Value::Object(payload)
    }

    /// 仅用当前轮 ASR 文本重试第一段，不带音频。
    fn transcript_payload(&self, request: &AudioFcRequest) -> Value {
        let mut messages = vec![json!({
            "role": "system",
            "content": self.system_prompt(),
        })];
        if self.config.include_history_in_audio {
            push_history(&mut messages, &request.history);
        }
        push_merged_tool_results(&mut messages, &request.merged_tool_results);
        messages.push(json!({
            "role": "user",
            "content": self.with_user_prefix(request.transcript.trim()),
        }));
        let mut payload = self.attach_tools(self.base_payload());
        payload.insert("messages".to_string(), Value::Array(messages));
        Value::Object(payload)
    }

    async fn post_stream(&self, payload: Value, sink: &dyn FcStreamSink) -> VoiceResult<String> {
        let mut builder = self.client.post(&self.config.endpoint).json(&payload);
        if !self.config.api_key.trim().is_empty() {
            builder = builder.bearer_auth(self.config.api_key.trim());
        }
        let response = builder.send().await.map_err(|error| {
            build_error(
                StatusCode::Error,
                format!("audio FC request failed: {}", error.without_url()),
            )
        })?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(build_error(
                StatusCode::Error,
                format!(
                    "audio FC http {}: {}",
                    status.as_u16(),
                    body.chars().take(300).collect::<String>()
                ),
            ));
        }

        if !response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.to_ascii_lowercase().contains("event-stream"))
        {
            // 某些部署忽略 stream:true，直接返回完整 JSON。
            let body: Value = response.json().await.map_err(|error| {
                build_error(
                    StatusCode::Error,
                    format!("audio FC response is not SSE/JSON: {error}"),
                )
            })?;
            let content = extract_message_content(&body)?;
            sink.on_text_delta(&content);
            return Ok(content);
        }

        let mut content = String::new();
        let mut buffer: Vec<u8> = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| {
                build_error(
                    StatusCode::Error,
                    format!("audio FC stream read failed: {error}"),
                )
            })?;
            buffer.extend_from_slice(&chunk);
            while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
                let line = buffer.drain(..=position).collect::<Vec<u8>>();
                let line = String::from_utf8_lossy(&line);
                if line
                    .trim()
                    .strip_prefix("data:")
                    .is_some_and(|data| data.trim() == "[DONE]")
                {
                    return Ok(content);
                }
                if let Some(delta) = parse_sse_line(line.trim_end_matches('\r').trim())? {
                    content.push_str(&delta);
                    sink.on_text_delta(&delta);
                }
            }
        }
        // 容忍最后一帧没有换行。
        let tail = String::from_utf8_lossy(&buffer);
        if let Some(delta) = parse_sse_line(tail.trim())? {
            content.push_str(&delta);
            sink.on_text_delta(&delta);
        }
        Ok(content)
    }
}

/// 全局递增的 voice 工具调用 id。
///
/// compact FC 每轮都从 `voice-tool-0` 开始编号，而 controller 的
/// abandoned-call/占位扫描是跨 turn 的：两个 turn 复用同一 callId 会让后继
/// turn 被误判成“旧 turn 的 abandon 调用”并 force-finish。这里在 FC 出口统一
/// 改写为进程内唯一 id。
static VOICE_TOOL_CALL_SEQ: AtomicU64 = AtomicU64::new(1);

fn uniquify_tool_call_ids(outcome: FcOutcome) -> FcOutcome {
    match outcome {
        FcOutcome::ToolCalls { calls } => FcOutcome::ToolCalls {
            calls: calls
                .into_iter()
                .map(|mut call| {
                    call.id = Some(format!(
                        "voice-tool-{}",
                        VOICE_TOOL_CALL_SEQ.fetch_add(1, Ordering::SeqCst)
                    ));
                    call
                })
                .collect(),
        },
        other => other,
    }
}

fn outcome_from_content(parser: &CompactToolCallParser, content: &str) -> VoiceResult<FcOutcome> {
    if content.trim().is_empty() {
        return Err(build_error(
            StatusCode::Error,
            "audio FC returned an empty response",
        ));
    }
    let parsed = parser.parse(content);
    log::debug!(
        "[voice-fc] calls={} rejects={} parse_errors={}",
        parsed.calls.len(),
        parsed.reject_count,
        parsed.errors.len()
    );
    Ok(match parsed.into_fc_outcome() {
        // 解析器漏识别时也绝不把工具调用原文当答案播报。
        FcOutcome::Answer { text } if contains_compact_tool_call(&text) => {
            if text.to_ascii_lowercase().contains("reject") {
                FcOutcome::Reject {
                    reason: "compact reject fallback".to_string(),
                }
            } else {
                FcOutcome::Error {
                    reason: format!("unparsed compact tool call: {text}"),
                }
            }
        }
        other => other,
    })
}

#[async_trait]
impl AudioFcPort for HttpAudioFcClient {
    fn answer_after_tools(&self) -> bool {
        self.config.answer_after_tools
    }

    async fn infer_audio(
        &self,
        request: AudioFcRequest,
        sink: &dyn FcStreamSink,
    ) -> VoiceResult<FcOutcome> {
        log::debug!(
            "[voice-fc] audio_bytes={} duration_ms={}",
            request.audio.len(),
            request.audio.duration_ms(),
        );
        if let Some(path) = self.config.debug_audio_path.as_deref() {
            if let Err(error) = std::fs::write(path, encode_wav(&request.audio)) {
                log::warn!("[voice-fc] debug audio dump failed: {error}");
            }
        }
        let payload = self.audio_payload(&request)?;
        let content = self.post_stream(payload, sink).await?;
        let mut outcome = outcome_from_content(&self.parser, &content)?;
        if matches!(outcome, FcOutcome::Reject { .. })
            && self.config.text_fallback_on_audio_reject
            && !request.transcript.trim().is_empty()
        {
            // 音频误拒时用 ASR 文本重试；文本也不接受则保留原 reject。
            let fallback = self
                .post_stream(self.transcript_payload(&request), sink)
                .await
                .and_then(|content| outcome_from_content(&self.parser, &content));
            if let Ok(fallback) = fallback {
                if matches!(
                    fallback,
                    FcOutcome::ToolCalls { .. } | FcOutcome::Answer { .. }
                ) {
                    log::info!("[voice-fc] audio reject recovered by transcript fallback");
                    outcome = fallback;
                }
            }
        }
        let outcome = uniquify_tool_call_ids(outcome);
        match &outcome {
            FcOutcome::Reject { .. } => sink.on_reject(),
            FcOutcome::ToolCalls { calls } => sink.on_tool_calls(calls),
            _ => {}
        }
        Ok(outcome)
    }

    async fn infer_text(
        &self,
        request: TextFcRequest,
        sink: &dyn FcStreamSink,
    ) -> VoiceResult<FcOutcome> {
        let content = self.post_stream(self.text_payload(&request), sink).await?;
        outcome_from_content(&self.parser, &content).map(uniquify_tool_call_ids)
    }
}

fn push_history(messages: &mut Vec<Value>, history: &[VoiceHistoryMessage]) {
    for message in history {
        let role = match message.role.as_str() {
            "assistant" => "assistant",
            // 紧凑 FC 后端没有 tools 协议，工具结果按普通 user 文本回灌。
            "tool" => "user",
            _ => "user",
        };
        let content = if message.role == "tool" {
            format!(
                "工具返回（{}）：{}",
                message.tool_name.as_deref().unwrap_or("unknown"),
                message.content
            )
        } else {
            message.content.clone()
        };
        messages.push(json!({"role": role, "content": content}));
    }
}

/// 把合并窗口里的旧工具结果作为“上一轮工具返回”注入第一段；不写入普通历史。
fn push_merged_tool_results(messages: &mut Vec<Value>, results: &[VoiceToolResult]) {
    for result in results {
        messages.push(json!({
            "role": "user",
            "content": format!(
                "上一轮工具返回（{}）：{}",
                result.name, result.output
            ),
        }));
    }
}

fn format_tool_calls(calls: &[ToolCall]) -> String {
    let mut blocks = Vec::with_capacity(calls.len());
    for call in calls {
        let args = compact_arguments(&call.arguments);
        if args.is_empty() {
            blocks.push(format!("<tool_call>{})</tool_call>", call.name));
        } else {
            blocks.push(format!("<tool_call>{}({args})</tool_call>", call.name));
        }
    }
    blocks.join("\n")
}

fn compact_arguments(raw: &str) -> String {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) else {
        return raw.trim().to_string();
    };
    map.iter()
        .map(|(key, value)| format!("{key}={}", compact_value(value)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn compact_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn format_tool_results(results: &[VoiceToolResult]) -> String {
    let payload = json!(results
        .iter()
        .map(|result| json!({
            "callId": result.call_id,
            "name": result.name,
            "output": result.output,
        }))
        .collect::<Vec<_>>());
    format!(
        "工具返回：{payload}。本次工具已经执行。如果用户请求已全部完成，请立即用一句简洁中文播报结果（带具体动作和数值），不要重复调用相同或相近的工具，也不要擅自扩大用户请求范围；只有工具返回明确缺少必要信息时才继续输出 <tool_call>。"
    )
}

/// 解析一行 SSE；返回文本增量。非 data 行、`[DONE]`、空 choices 返回 `None`。
fn parse_sse_line(line: &str) -> VoiceResult<Option<String>> {
    let Some(data) = line.strip_prefix("data:") else {
        return Ok(None);
    };
    let data = data.trim();
    if data.is_empty() || data == "[DONE]" {
        return Ok(None);
    }
    let value: Value = serde_json::from_str(data).map_err(|error| {
        build_error(
            StatusCode::Error,
            format!("audio FC invalid SSE data: {error}"),
        )
    })?;
    if let Some(error) = value.get("error") {
        return Err(build_error(
            StatusCode::Error,
            format!("audio FC stream error: {error}"),
        ));
    }
    let Some(choice) = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
    else {
        return Ok(None);
    };
    let delta = choice
        .get("delta")
        .and_then(|delta| delta.get("content"))
        .and_then(Value::as_str);
    let message = choice
        .get("message")
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str);
    Ok(delta
        .or(message)
        .filter(|text| !text.is_empty())
        .map(str::to_string))
}

fn extract_message_content(body: &Value) -> VoiceResult<String> {
    if let Some(error) = body.get("error") {
        return Err(build_error(
            StatusCode::Error,
            format!("audio FC response error: {error}"),
        ));
    }
    let content = body
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if content.trim().is_empty() {
        return Err(build_error(
            StatusCode::Error,
            "audio FC response has no message content",
        ));
    }
    Ok(content.to_string())
}

/// 将 PCM16 单/多声道音频封装为 WAV；该后端只接受完整容器。
fn encode_wav(segment: &AudioSegment) -> Vec<u8> {
    let data_len = segment.pcm16.len() as u32;
    let channels = segment.channels.max(1);
    let sample_rate = segment.sample_rate_hz.max(1);
    let block_align = channels.saturating_mul(2);
    let byte_rate = sample_rate.saturating_mul(block_align as u32);
    let mut wav = Vec::with_capacity(44 + segment.pcm16.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&segment.pcm16);
    wav
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::voice::AudioSegment;

    fn client() -> HttpAudioFcClient {
        HttpAudioFcClient::new(HttpAudioFcConfig::new(
            "http://example.invalid",
            "",
            "test-model",
            "你是工具调用助手，只输出工具调用或 reject。",
        ))
        .unwrap()
    }

    #[test]
    fn wav_header_is_riff_pcm16() {
        let segment = AudioSegment::new(vec![0u8; 320], 16_000, 1);
        let wav = encode_wav(&segment);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(u32::from_le_bytes(wav[16..20].try_into().unwrap()), 16);
        assert_eq!(u16::from_le_bytes(wav[20..22].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 320);
        assert_eq!(wav.len(), 44 + 320);
    }

    #[test]
    fn audio_payload_contains_text_and_wav_audio() {
        let client = client();
        let request = AudioFcRequest {
            session_id: "s1".to_string(),
            utterance_id: "u1".to_string(),
            transcript: "打开车窗".to_string(),
            audio: AudioSegment::new(vec![0u8; 320], 16_000, 1),
            format: AudioFormat::Wav,
            history: vec![VoiceHistoryMessage {
                role: "user".to_string(),
                content: "上一轮".to_string(),
                tool_call_id: None,
                tool_name: None,
            }],
            merged_tool_results: Vec::new(),
            prompt_version: "v1".to_string(),
        };
        let payload = client.audio_payload(&request).unwrap();
        let messages = payload["messages"].as_array().unwrap();
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[1]["content"], "上一轮");
        assert_eq!(messages[2]["content"][0]["text"], "打开车窗");
        assert_eq!(messages[2]["content"][1]["input_audio"]["format"], "wav");
        assert_eq!(payload["stream"], false);
        assert!(payload.get("tools").is_none());
    }

    #[test]
    fn audio_payload_prepends_user_text_prefix() {
        let mut config = HttpAudioFcConfig::new(
            "http://example.invalid",
            "",
            "test-model",
            "你是工具调用助手，只输出工具调用或 reject。",
        );
        config.user_text_prefix = "音源位置：MainDrive".to_string();
        let client = HttpAudioFcClient::new(config).unwrap();
        let request = AudioFcRequest {
            session_id: "s1".to_string(),
            utterance_id: "u1".to_string(),
            transcript: "打开车窗".to_string(),
            audio: AudioSegment::new(vec![0u8; 320], 16_000, 1),
            format: AudioFormat::Wav,
            history: Vec::new(),
            merged_tool_results: Vec::new(),
            prompt_version: "v1".to_string(),
        };
        let payload = client.audio_payload(&request).unwrap();
        let messages = payload["messages"].as_array().unwrap();
        assert_eq!(
            messages[1]["content"][0]["text"],
            "音源位置：MainDrive\n打开车窗"
        );
    }

    #[test]
    fn tools_are_attached_to_audio_and_text_rounds() {
        let client = HttpAudioFcClient::new(
            HttpAudioFcConfig::new("http://example.invalid", "", "test-model", "prompt")
                .with_tools(json!([{
                    "type": "function",
                    "function": {"name": "setFanSpeed"}
                }])),
        )
        .unwrap();
        let audio_request = AudioFcRequest {
            session_id: "s1".to_string(),
            utterance_id: "u1".to_string(),
            transcript: "风量调到3档".to_string(),
            audio: AudioSegment::new(vec![0u8; 320], 16_000, 1),
            format: AudioFormat::Wav,
            history: Vec::new(),
            merged_tool_results: Vec::new(),
            prompt_version: "v1".to_string(),
        };
        let audio_payload = client.audio_payload(&audio_request).unwrap();
        assert!(audio_payload.get("tools").is_some());
        assert_eq!(audio_payload["tool_choice"], "auto");

        let text_request = TextFcRequest {
            session_id: "s1".to_string(),
            turn_id: "t1".to_string(),
            history: Vec::new(),
            rounds: vec![TextFcRound {
                tool_calls: vec![ToolCall::new("c1", "setFanSpeed", "{\"value\":3}")],
                tool_results: vec![VoiceToolResult {
                    call_id: "c1".to_string(),
                    name: "setFanSpeed".to_string(),
                    output: "{\"success\":true}".to_string(),
                }],
            }],
            final_answer: false,
        };
        let text_payload = client.text_payload(&text_request);
        assert!(text_payload.get("tools").is_some());
        assert_eq!(text_payload["tool_choice"], "auto");

        let mut final_request = text_request.clone();
        final_request.final_answer = true;
        let final_payload = client.text_payload(&final_request);
        assert!(final_payload.get("tools").is_none());
        assert!(final_payload.get("tool_choice").is_none());
    }

    #[test]
    fn final_summary_payload_covers_merged_results() {
        let client = HttpAudioFcClient::new(
            HttpAudioFcConfig::new("http://example.invalid", "", "test-model", "prompt")
                .with_final_answer_system_prompt(
                    "逐项播报所有工具结果，包括上一轮合并进来的结果，不得遗漏。",
                ),
        )
        .unwrap();
        let request = TextFcRequest {
            session_id: "s1".to_string(),
            turn_id: "t2".to_string(),
            history: vec![
                VoiceHistoryMessage {
                    role: "user".to_string(),
                    content: "打开车窗".to_string(),
                    tool_call_id: None,
                    tool_name: None,
                },
                VoiceHistoryMessage {
                    role: "user".to_string(),
                    content: "空调调到28度".to_string(),
                    tool_call_id: None,
                    tool_name: None,
                },
            ],
            rounds: vec![
                TextFcRound {
                    tool_calls: vec![ToolCall::new("c1", "setWindowPosition", "{}")],
                    tool_results: vec![VoiceToolResult {
                        call_id: "c1".to_string(),
                        name: "setWindowPosition".to_string(),
                        output: "{\"window\":\"frontLeft\",\"value\":100}".to_string(),
                    }],
                },
                TextFcRound {
                    tool_calls: vec![ToolCall::new("c2", "setAcTemperature", "{}")],
                    tool_results: vec![VoiceToolResult {
                        call_id: "c2".to_string(),
                        name: "setAcTemperature".to_string(),
                        output: "{\"temperature\":28}".to_string(),
                    }],
                },
            ],
            final_answer: true,
        };
        let payload = client.text_payload(&request);
        assert!(payload.get("tools").is_none());
        let messages = payload["messages"].as_array().unwrap();
        assert_eq!(
            messages[0]["content"],
            "逐项播报所有工具结果，包括上一轮合并进来的结果，不得遗漏。"
        );
        let user = messages[1]["content"].as_str().unwrap();
        assert!(user.contains("空调调到28度"));
        assert!(user.contains("setWindowPosition"));
        assert!(user.contains("setAcTemperature"));
    }

    #[test]
    fn text_payload_replays_tool_calls_and_results() {
        let client = client();
        let request = TextFcRequest {
            session_id: "s1".to_string(),
            turn_id: "t1".to_string(),
            history: Vec::new(),
            rounds: vec![TextFcRound {
                tool_calls: vec![ToolCall::new("c1", "setFanSpeed", "{\"value\":3}")],
                tool_results: vec![VoiceToolResult {
                    call_id: "c1".to_string(),
                    name: "setFanSpeed".to_string(),
                    output: "{\"success\":true}".to_string(),
                }],
            }],
            final_answer: false,
        };
        let payload = client.text_payload(&request);
        let messages = payload["messages"].as_array().unwrap();
        assert_eq!(
            messages[1]["content"],
            "<tool_call>setFanSpeed(value=3)</tool_call>"
        );
        assert!(messages[2]["content"]
            .as_str()
            .unwrap()
            .starts_with("工具返回："));
        assert_eq!(payload["stream"], false);
        // `client()` 未配置 tools；挂载行为由
        // `tools_are_attached_to_audio_and_text_rounds` 覆盖。
        assert!(payload.get("tools").is_none());
    }

    #[test]
    fn voice_tool_call_ids_are_unique_across_rounds() {
        let call = ToolCall::new("voice-tool-0", "setFanSpeed", "{}");
        let first = uniquify_tool_call_ids(FcOutcome::ToolCalls {
            calls: vec![call.clone()],
        });
        let second = uniquify_tool_call_ids(FcOutcome::ToolCalls { calls: vec![call] });
        let first_id = match first {
            FcOutcome::ToolCalls { calls } => calls[0].id.clone().unwrap_or_default(),
            other => panic!("unexpected outcome: {other:?}"),
        };
        let second_id = match second {
            FcOutcome::ToolCalls { calls } => calls[0].id.clone().unwrap_or_default(),
            other => panic!("unexpected outcome: {other:?}"),
        };
        assert!(!first_id.is_empty());
        assert!(!second_id.is_empty());
        assert_ne!(first_id, second_id);
    }

    #[test]
    fn sse_line_ignores_keepalive_and_done() {
        assert_eq!(parse_sse_line(": ping").unwrap(), None);
        assert_eq!(parse_sse_line("data: [DONE]").unwrap(), None);
        let delta =
            parse_sse_line(r#"data: {"choices":[{"delta":{"content":"<tool_call>"}}]}"#).unwrap();
        assert_eq!(delta.as_deref(), Some("<tool_call>"));
    }

    #[test]
    fn rejects_mp3_segment() {
        let client = client();
        let request = AudioFcRequest {
            session_id: "s1".to_string(),
            utterance_id: "u1".to_string(),
            transcript: String::new(),
            audio: AudioSegment::new(vec![0u8; 320], 16_000, 1),
            format: AudioFormat::Mp3,
            history: Vec::new(),
            merged_tool_results: Vec::new(),
            prompt_version: "v1".to_string(),
        };
        let error = client.audio_payload(&request).unwrap_err();
        assert!(error.message().contains("only wav is supported"));
    }

    #[test]
    fn requires_model_and_prompt() {
        let error = HttpAudioFcClient::new(HttpAudioFcConfig::new(
            "http://example.invalid",
            "",
            "",
            "prompt",
        ))
        .err()
        .expect("empty model must fail");
        assert!(error.message().contains("model is required"));

        let error = HttpAudioFcClient::new(HttpAudioFcConfig::new(
            "http://example.invalid",
            "",
            "model",
            " ",
        ))
        .err()
        .expect("empty prompt must fail");
        assert!(error.message().contains("system_prompt is required"));
    }
}
