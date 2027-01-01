//! 语音端口仅描述媒体、推理和播报契约，不持有会话或设备连接。

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::models::tool_call::ToolCall;

/// 语音链路统一返回类型。
pub type VoiceResult<T> = Result<T, BaseError>;

fn voice_error(message: impl Into<String>) -> BaseError {
    build_error(StatusCode::Error, message)
}

/// 一帧宿主采集的 PCM16 音频。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioFrame {
    /// 小端 PCM16 字节；长度必须为偶数。
    pub pcm16: Vec<u8>,
    /// 采样率，当前链路固定 16 kHz。
    pub sample_rate_hz: u32,
    /// 声道数，当前链路固定单声道。
    pub channels: u16,
}

impl AudioFrame {
    /// 构造一帧音频。
    pub fn new(pcm16: Vec<u8>, sample_rate_hz: u32, channels: u16) -> Self {
        Self {
            pcm16,
            sample_rate_hz,
            channels,
        }
    }

    /// 帧时长（毫秒），按单声道 16-bit 计算。
    pub fn duration_ms(&self) -> u64 {
        if self.sample_rate_hz == 0 || self.channels == 0 {
            return 0;
        }
        let samples = self.pcm16.len() as u64 / 2;
        samples.saturating_mul(1_000) / (self.sample_rate_hz as u64 * self.channels as u64)
    }

    /// 是否为空帧。
    pub fn is_empty(&self) -> bool {
        self.pcm16.is_empty()
    }
}

/// 编码后的音频格式；P0 只声明蓝区已验证的两种容器。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioFormat {
    Wav,
    Mp3,
}

impl AudioFormat {
    /// 返回 wire 名（`wav` / `mp3`）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
        }
    }
}

/// 一个 Utterance 的完整 PCM16 音频缓冲。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioSegment {
    /// 小端 PCM16 字节。
    pub pcm16: Vec<u8>,
    /// 采样率。
    pub sample_rate_hz: u32,
    /// 声道数。
    pub channels: u16,
}

impl AudioSegment {
    /// 构造一个音频段。
    pub fn new(pcm16: Vec<u8>, sample_rate_hz: u32, channels: u16) -> Self {
        Self {
            pcm16,
            sample_rate_hz,
            channels,
        }
    }

    /// 音频时长（毫秒）。
    pub fn duration_ms(&self) -> u64 {
        AudioFrame::new(self.pcm16.clone(), self.sample_rate_hz, self.channels).duration_ms()
    }

    /// 是否为空音频。
    pub fn is_empty(&self) -> bool {
        self.pcm16.is_empty()
    }

    /// 字节数。
    pub fn len(&self) -> usize {
        self.pcm16.len()
    }
}

/// Utterance 音频的存取端口；turn executor 只拿 `utterance_id`，不把大段
/// base64 放进 turn message。
pub trait AudioSegmentStore: Send + Sync {
    /// 保存一个 Utterance 的音频。
    fn put(&self, utterance_id: &str, segment: AudioSegment);
    /// 取出并删除。
    fn take(&self, utterance_id: &str) -> Option<AudioSegment>;
    /// 丢弃。
    fn remove(&self, utterance_id: &str);
}

/// 进程内默认实现。
#[derive(Debug, Default)]
pub struct InMemoryAudioSegmentStore {
    segments: Mutex<HashMap<String, AudioSegment>>,
}

impl AudioSegmentStore for InMemoryAudioSegmentStore {
    fn put(&self, utterance_id: &str, segment: AudioSegment) {
        if utterance_id.trim().is_empty() {
            return;
        }
        let mut map = self.segments.lock().expect("audio segment store poisoned");
        map.insert(utterance_id.to_string(), segment);
    }

    fn take(&self, utterance_id: &str) -> Option<AudioSegment> {
        let mut map = self.segments.lock().expect("audio segment store poisoned");
        map.remove(utterance_id)
    }

    fn remove(&self, utterance_id: &str) {
        let mut map = self.segments.lock().expect("audio segment store poisoned");
        map.remove(utterance_id);
    }
}

impl InMemoryAudioSegmentStore {
    /// 当前缓存的音频段数量。
    pub fn len(&self) -> usize {
        self.segments
            .lock()
            .expect("audio segment store poisoned")
            .len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// 车机 ASR 的拒识类型，映射云侧 `AsrRecognizePayload.rejection`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AsrRejection {
    /// 确定性拒识：丢弃该帧。
    Reject { confidence: Option<f32> },
    /// 多轮追问：需要结合历史裁决。
    MultiTurn { confidence: Option<f32> },
}

/// ASR 的一次最终结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AsrFinal {
    /// Utterance id，用于去重和关联音频缓冲。
    pub utterance_id: String,
    /// ASR 转写文本；历史只存文本。
    pub text: String,
    /// 可选拒识信息。
    pub rejection: Option<AsrRejection>,
}

/// ASR 端口配置。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsrConfig {
    /// 语言提示，例如 `zh-CN`。
    pub language: Option<String>,
    /// 采样率。
    pub sample_rate_hz: u32,
}

/// 流式 ASR 端口。
pub trait AsrPort: Send + Sync {
    /// 建立 ASR 连接。
    fn start(&self, config: AsrConfig) -> VoiceResult<()>;
    /// 送入一帧音频。
    fn push_audio(&self, frame: &AudioFrame) -> VoiceResult<()>;
    /// 结束 ASR 会话。
    fn stop(&self) -> VoiceResult<()>;
}

/// DVM 的声学状态；不用于语义拒识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceState {
    Idle,
    Listen,
    Interrupt,
    Speak,
}

/// 端侧 voice turn 的编排状态（与 DVM 声学状态区分）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceRuntimeState {
    Idle,
    Listening,
    Thinking,
    Speaking,
}

/// DVM 会话状态。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceSessionStatus {
    /// 是否有活跃会话。
    pub active: bool,
    /// 是否被其他会话占用。
    pub busy: bool,
    /// 当前 session id。
    pub session_id: Option<String>,
    /// 空闲秒数。
    pub idle_secs: u64,
}

/// DVM 端口配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplexVoiceConfig {
    /// 服务地址。
    pub endpoint: String,
    /// 可选鉴权 token。
    pub token: Option<String>,
    /// 采样率。
    pub sample_rate_hz: u32,
    /// 帧长（毫秒）。
    pub frame_ms: u32,
}

/// DVM 的声学控制面；只提供状态与 `text/text_end` 回灌，不提供语义拒识。
pub trait DuplexVoicePort: Send + Sync {
    /// 建立常驻会话。
    fn start(&self, config: DuplexVoiceConfig) -> VoiceResult<()>;
    /// 送入一帧音频。
    fn push_audio(&self, frame: &AudioFrame) -> VoiceResult<()>;
    /// 把助手回复文本回灌给 DVM。
    fn feed_text(&self, text: &str) -> VoiceResult<()>;
    /// 结束本轮文本回灌。
    fn stop_text_feed(&self) -> VoiceResult<()>;
    /// 结束会话。
    fn finish(&self) -> VoiceResult<()>;
    /// 查询状态。
    fn status(&self) -> VoiceResult<VoiceSessionStatus>;
}

/// TTS 端口；宿主实现 Android TTS / 车机 TTS。
pub trait TtsPort: Send + Sync {
    /// 播报一段文本。
    fn speak(&self, text: &str) -> VoiceResult<()>;
    /// 立即停止播报。
    fn stop(&self) -> VoiceResult<()>;
}

/// 对齐云侧 `UserInteractionNotifyStreamState(interrupt)` 的宿主中断通知。
pub trait VoiceInterruptSink: Send + Sync {
    /// 门控 accept 后通知宿主打断旧播报。
    fn on_interrupt(&self, session_id: &str, reason: &str);
}

/// 语音 turn 的宿主事件监听；JNI 后续映射为 `VoiceListener`。
/// 宿主提供的工具结果播报模板；`answer_after_tools` 收尾时用它生成
/// assistant 答案，让实际播报内容进入对话上下文。
pub trait VoiceToolResultSummarizer: Send + Sync {
    fn summarize(&self, results: &[VoiceToolResult]) -> Option<String>;
}

/// 语音会话事件监听器。回调可能由运行时工作线程并发触发，应尽快返回。
pub trait VoiceTurnListener: Send + Sync {
    /// 会话状态变化（idle/listening/thinking/speaking）。
    fn on_state(&self, _state: VoiceRuntimeState) {}
    /// FC answer 已产出；宿主可用于 UI/TTS 兜底。
    fn on_reply(&self, _turn_id: &str, _text: &str) {}
    /// 本轮 reject / ASR 预拒识；宿主回 keepalive。
    fn on_reject(&self, _turn_id: &str, _reason: &str) {}
    /// 语音链路错误。
    fn on_error(&self, _message: &str) {}

    /// 第一段 FC 产出了工具调用（A 投影）。
    fn on_tool_call(&self, _turn_id: &str, _calls: &[ToolCall]) {}

    /// 工具执行结果（T 投影）。
    fn on_tool_result(&self, _turn_id: &str, _results: &[VoiceToolResult]) {}
}

/// 把第一段 FC 的 A(tool_call) 和工具 T(result) 投影到 turn 历史/事件。
///
/// 蓝区 FC 的 wire 仍使用 user 文本“工具返回”，该投影只影响 core 的
/// `VoiceHistoryMessage` 和宿主事件，不改变发给模型的 role。
pub trait VoiceTurnProjection: Send + Sync {
    /// 第一段 FC 返回工具调用后调用。
    fn project_tool_calls(&self, session_id: &str, turn_id: &str, calls: &[ToolCall]);
    /// 工具执行完成后调用。
    fn project_tool_results(&self, session_id: &str, turn_id: &str, results: &[VoiceToolResult]);
}

/// 语音 turn 的 UA 原子化门控；由 `SessionUaGate` 适配，供自定义 executor 使用。
#[async_trait]
pub trait VoiceTurnGate: Send + Sync {
    /// 等待前一个 turn 的第一个 A 提交（或 skipped）。
    async fn await_prior_first_a(&self, session_id: &str, turn_seq: i32);
}

/// 蓝区 FC 的输出，也是本轮的门控结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FcOutcome {
    /// 静默 keepalive；不打断旧播报。
    Reject { reason: String },
    /// 直接回答。
    Answer { text: String },
    /// 需要执行工具。
    ToolCalls { calls: Vec<ToolCall> },
    /// FC 输出不可解析/调用失败。
    Error { reason: String },
}

/// 写入历史的一条文本消息；字段与 Java 历史消息保持兼容。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceHistoryMessage {
    /// user / assistant / tool。
    pub role: String,
    /// 文本内容。
    pub content: String,
    /// tool 消息对应的调用 id。
    pub tool_call_id: Option<String>,
    /// tool 消息的工具名。
    pub tool_name: Option<String>,
}

/// 播报生命周期事件；供宿主/JNI 回调使用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceSpeakEvent {
    Start { turn_id: String, text: String },
    End { turn_id: String },
    Interrupt { turn_id: String, reason: String },
}

/// turn 状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceTaskState {
    Pending,
    Running,
    Completed,
    Cancelled,
    Failed,
}

/// turn 控制端口；供宿主/JNI 取消和查询。
pub trait VoiceTurnControl: Send + Sync {
    /// 取消一轮；返回是否实际取消。
    fn cancel(&self, session_id: &str, task_id: &str, reason: &str) -> bool;
    /// 查询一轮状态。
    fn task_state(&self, session_id: &str, task_id: &str) -> Option<VoiceTaskState>;
}

/// matcher 上下文；对应 `openjiuwen_extension` 的 matcher 概念。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceMatchContext {
    pub session_id: String,
    pub interaction_id: Option<String>,
    pub messages: Vec<VoiceHistoryMessage>,
    pub history_queries: Vec<String>,
}

/// matcher 结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceMatchResult {
    NoMatch,
    Matched {
        task_type: String,
        parameters_json: String,
    },
    QaMatched {
        answer: String,
    },
}

/// matcher 扩展点；对应 `openjiuwen_extension` 的 `TaskMatcher`。端侧默认不注册，
/// 保留给云侧兼容。
pub trait VoiceMatcher: Send + Sync {
    fn matcher_id(&self) -> &str;
    fn priority(&self) -> u32;
    fn match_query(&self, query: &str, context: &VoiceMatchContext) -> VoiceMatchResult;
}

/// 工具执行结果；`voice` 本地类型，避免依赖 `tools`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceToolResult {
    pub call_id: String,
    pub name: String,
    pub output: String,
}

/// 语音 turn 的工具执行端口；由宿主/JNI 接到现有工具能力。
#[async_trait]
pub trait VoiceToolExecutor: Send + Sync {
    /// 执行一组 FC 工具调用，返回与调用顺序一致的结果。
    async fn execute_tools(
        &self,
        session_id: &str,
        turn_id: &str,
        calls: &[ToolCall],
    ) -> VoiceResult<Vec<VoiceToolResult>>;
}

/// 第一段音频 FC 请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioFcRequest {
    pub session_id: String,
    pub utterance_id: String,
    /// 当前轮的 ASR 转写；与音频一起送入 FC，便于模型对齐文本与声学输入。
    /// 可以为空（ASR 未出文本时只送音频）。
    pub transcript: String,
    pub audio: AudioSegment,
    pub format: AudioFormat,
    pub history: Vec<VoiceHistoryMessage>,
    /// 合并窗口里旧 turn 已完成的工具结果；作为“上一轮工具返回”注入，
    /// 不属于普通历史。
    pub merged_tool_results: Vec<VoiceToolResult>,
    pub prompt_version: String,
}

/// 一次 text FC 工具轮：模型输出的工具调用 + 对应执行结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextFcRound {
    pub tool_calls: Vec<ToolCall>,
    pub tool_results: Vec<VoiceToolResult>,
}

/// 第二段纯文本 FC 请求。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextFcRequest {
    pub session_id: String,
    pub turn_id: String,
    pub history: Vec<VoiceHistoryMessage>,
    /// 本 turn 内已经发生的工具轮次，按时间顺序排列。
    #[serde(default)]
    pub rounds: Vec<TextFcRound>,
    /// 达到工具轮数上限后的收尾请求：不再挂 tools，要求直接回答。
    #[serde(default)]
    pub final_answer: bool,
}

/// FC 流式输出回调；实现可以只使用需要的回调。
pub trait FcStreamSink: Send + Sync {
    fn on_text_delta(&self, _delta: &str) {}
    fn on_reject(&self) {}
    fn on_tool_calls(&self, _calls: &[ToolCall]) {}
}

/// 蓝区 FC 端口；生产实现是 HTTP/SSE，测试使用 mock。
///
/// 两个方法都是异步的：生产实现需要等待 HTTP/SSE；音频输入本身是完整
/// 容器（非流式），但输出 token 仍通过 `sink` 流式回调。
#[async_trait]
pub trait AudioFcPort: Send + Sync {
    /// 实时语音模型允许重合并的工具名。非空时输入可抢占未播报的工具轮，默认排队。
    /// 名称须在一次绑定期间保持不变。只有同名、完整且未超时的工具组才可重入窗口。
    fn interruptible_tool(&self) -> Option<&str> {
        None
    }

    /// 第一段：音频 + 文本历史 → reject / answer / tool calls。
    async fn infer_audio(
        &self,
        request: AudioFcRequest,
        sink: &dyn FcStreamSink,
    ) -> VoiceResult<FcOutcome>;
    /// 第二段：纯文本工具结果 → answer / 继续 tool calls / reject。
    async fn infer_text(
        &self,
        request: TextFcRequest,
        sink: &dyn FcStreamSink,
    ) -> VoiceResult<FcOutcome>;

    /// 工具执行后是否直接收尾（不再调用模型）。宿主可通过该开关关闭 ReAct
    /// 的后续模型轮，由播报层按模板生成结果。
    fn answer_after_tools(&self) -> bool {
        false
    }
}

/// 校验音频段长度与采样参数；宿主/JNI 入口可复用。
pub fn validate_audio_segment(segment: &AudioSegment) -> VoiceResult<()> {
    if segment.pcm16.is_empty() {
        return Err(voice_error("audio segment is empty"));
    }
    if segment.pcm16.len() % 2 != 0 {
        return Err(voice_error("PCM16 byte length must be even"));
    }
    if segment.sample_rate_hz == 0 || segment.channels == 0 {
        return Err(voice_error("sample_rate_hz and channels must be positive"));
    }
    if segment.pcm16.len() % (2 * usize::from(segment.channels)) != 0 {
        return Err(voice_error("PCM16 frame is missing a channel"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(samples: usize) -> Vec<u8> {
        vec![0u8; samples * 2]
    }

    #[test]
    fn audio_frame_duration() {
        let frame = AudioFrame::new(pcm(3_840), 16_000, 1);
        assert_eq!(frame.duration_ms(), 240);
        assert!(!frame.is_empty());
    }

    #[test]
    fn audio_segment_store_roundtrip() {
        let store = InMemoryAudioSegmentStore::default();
        store.put("u1", AudioSegment::new(pcm(16_000), 16_000, 1));
        assert_eq!(store.len(), 1);
        let segment = store.take("u1").expect("segment");
        assert_eq!(segment.duration_ms(), 1_000);
        assert!(store.is_empty());
    }

    #[test]
    fn validate_audio_segment_rejects_bad_pcm() {
        assert!(validate_audio_segment(&AudioSegment::new(vec![0], 16_000, 1)).is_err());
        assert!(validate_audio_segment(&AudioSegment::new(vec![], 16_000, 1)).is_err());
        assert!(validate_audio_segment(&AudioSegment::new(pcm(1), 16_000, 1)).is_ok());
    }

    #[test]
    fn fc_outcome_serde_roundtrip() {
        let outcome = FcOutcome::ToolCalls {
            calls: vec![ToolCall::new("id", "setVolume", "{\"value\":5}")],
        };
        let json = serde_json::to_string(&outcome).unwrap();
        let back: FcOutcome = serde_json::from_str(&json).unwrap();
        assert_eq!(outcome, back);
    }
}
