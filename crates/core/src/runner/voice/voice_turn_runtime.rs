//! 语音 turn 编排：ASR final → 音频缓冲 → `VoiceAgentTurnExecutor`
//! （controller/matcher/ReactLoop）→ TTS + DVM text feed。
//!
//! 放在 `runner` 层的原因同 `VoiceAgentTurnExecutor`：它启动
//! `DuplexTurnRegistry` 的 foreground turn，而 `duplexagent` 不能依赖
//! `runner`。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::voice::contains_compact_tool_call;
use crate::duplexagent::voice::registry::{self, VoiceSessionContext};
use crate::duplexagent::voice::{
    validate_audio_segment, AsrConfig, AsrFinal, AsrPort, AsrRejection, AudioFcPort, AudioFrame,
    AudioSegment, AudioSegmentStore, DuplexVoiceConfig, DuplexVoicePort, TtsPort,
    VoiceInterruptSink, VoiceRuntimeState, VoiceState, VoiceToolResultSummarizer,
    VoiceTurnListener,
};
use crate::runner::duplex_turns::{
    merge_window_clear_session, DuplexLateResultPolicy, DuplexTurnConfig, DuplexTurnEventSink,
    DuplexTurnExecutor, DuplexTurnRegistry, DuplexTurnStartRequest, TurnKind,
};

/// 语音 runtime 配置。
#[derive(Debug, Clone)]
pub struct VoiceTurnRuntimeConfig {
    /// ASR 配置。
    pub asr_config: AsrConfig,
    /// DVM 配置；`None` 时不启动 DVM。
    pub duplex_config: Option<DuplexVoiceConfig>,
    /// turn/merge window（毫秒），默认 4000。
    pub merge_window_ms: u64,
    /// 单次 Utterance 最大 PCM 字节数，默认 15s@16k/mono。
    pub max_utterance_bytes: usize,
}

impl Default for VoiceTurnRuntimeConfig {
    fn default() -> Self {
        Self {
            asr_config: AsrConfig::default(),
            duplex_config: None,
            merge_window_ms: 4_000,
            max_utterance_bytes: 16_000 * 2 * 15,
        }
    }
}

/// 一次语音会话的宿主依赖。执行器和运行时应共享同一个音频段存储。
pub struct VoiceTurnRuntimeDeps {
    /// 非空会话标识，用于关联文本和语音轮。
    pub session_id: String,
    /// 前台语音轮执行器，通过语音段标识读取音频。
    pub executor: Arc<dyn DuplexTurnExecutor>,
    /// 暂存已确认语音段，建议每个运行时使用独立存储。
    pub segments: Arc<dyn AudioSegmentStore>,
    /// 播放回复或停止当前播报。
    pub tts: Arc<dyn TtsPort>,
    /// 在语音打断生效后通知宿主。
    pub interrupt_sink: Arc<dyn VoiceInterruptSink>,
    /// 可选双工语音端口，启用时需设置 duplex_config。
    pub voice: Option<Arc<dyn DuplexVoicePort>>,
    /// 可选语音识别端口。宿主也可直接提交识别结果。
    pub asr: Option<Arc<dyn AsrPort>>,
    /// 可选的状态、回复和拒识事件监听器。
    pub listener: Option<Arc<dyn VoiceTurnListener>>,
    /// 宿主工具结果模板；用于 answer_after_tools 收尾。
    pub summarizer: Option<Arc<dyn VoiceToolResultSummarizer>>,
    /// 本 session 的 FC 端口；用于 background_delegation_handoff 文本轮的
    /// 模型调用兜底，避免回落到文本 Agent 模型。
    pub fc: Option<Arc<dyn AudioFcPort>>,
    /// 文本续轮的最大工具轮数，最小为 1。
    pub max_tool_rounds: usize,
    /// 语音识别、合并窗口和音频缓冲配置。
    pub config: VoiceTurnRuntimeConfig,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Lifecycle {
    Created,
    Started,
    Stopped,
}

struct RuntimeState {
    lifecycle: Lifecycle,
    pending: HashMap<String, String>,
    audio: Vec<u8>,
    state: VoiceRuntimeState,
    current_turn_id: Option<String>,
    barge_candidate: bool,
    buffer_sample_rate_hz: u32,
    buffer_channels: u16,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            state: VoiceRuntimeState::Idle,
            lifecycle: Lifecycle::Created,
            pending: HashMap::new(),
            audio: Vec::new(),
            current_turn_id: None,
            barge_candidate: false,
            buffer_sample_rate_hz: 16_000,
            buffer_channels: 1,
        }
    }
}

struct Inner {
    session_id: String,
    registry: Arc<DuplexTurnRegistry>,
    executor: Arc<dyn DuplexTurnExecutor>,
    segments: Arc<dyn AudioSegmentStore>,
    tts: Arc<dyn TtsPort>,
    interrupt_sink: Arc<dyn VoiceInterruptSink>,
    voice: Option<Arc<dyn DuplexVoicePort>>,
    asr: Option<Arc<dyn AsrPort>>,
    listener: Option<Arc<dyn VoiceTurnListener>>,
    config: VoiceTurnRuntimeConfig,
    state: Mutex<RuntimeState>,
}

impl Inner {
    fn notify_state(&self, state: VoiceRuntimeState) {
        if let Some(listener) = &self.listener {
            listener.on_state(state);
        }
    }

    fn notify_error(&self, message: impl Into<String>) {
        let message = message.into();
        log::warn!("[voice-turn] session={} error={}", self.session_id, message);
        if let Some(listener) = &self.listener {
            listener.on_error(&message);
        }
    }

    fn set_state(&self, state: VoiceRuntimeState) {
        let mut guard = self.state.lock().expect("voice runtime state poisoned");
        if guard.lifecycle != Lifecycle::Stopped && guard.state != state {
            guard.state = state;
            drop(guard);
            self.notify_state(state);
        }
    }

    fn append_audio(&self, frame: &AudioFrame) -> Result<(), BaseError> {
        let mut state = self.state.lock().expect("voice runtime state poisoned");
        if state.lifecycle == Lifecycle::Stopped {
            return Err(build_error(StatusCode::Error, "voice session is stopped"));
        }
        if frame.is_empty() {
            return Ok(());
        }
        let stride = 2 * usize::from(frame.channels);
        if frame.sample_rate_hz == 0 || stride == 0 || frame.pcm16.len() % stride != 0 {
            return Err(build_error(StatusCode::Error, "invalid PCM16 frame"));
        }
        if !state.audio.is_empty()
            && (state.buffer_sample_rate_hz != frame.sample_rate_hz
                || state.buffer_channels != frame.channels)
        {
            return Err(build_error(
                StatusCode::Error,
                "PCM format changed during utterance",
            ));
        }
        state.buffer_sample_rate_hz = frame.sample_rate_hz;
        state.buffer_channels = frame.channels;
        // 丢弃最早的完整采样，禁止把一个声道的中间字节当成下一帧开头。
        let max = self.config.max_utterance_bytes / stride * stride;
        let incoming = &frame.pcm16[frame.pcm16.len().saturating_sub(max)..];
        let excess = (state.audio.len() + incoming.len()).saturating_sub(max);
        state.audio.drain(..excess);
        state.audio.extend_from_slice(incoming);
        Ok(())
    }

    fn trim_audio_to_ms(&self, keep_ms: u64) {
        let mut state = self.state.lock().expect("voice runtime state poisoned");
        let samples = keep_ms.saturating_mul(u64::from(state.buffer_sample_rate_hz)) / 1_000;
        let bytes = samples.saturating_mul(2 * u64::from(state.buffer_channels));
        let excess = state
            .audio
            .len()
            .saturating_sub(usize::try_from(bytes).unwrap_or(usize::MAX));
        state.audio.drain(..excess);
    }

    fn current(&self, id: &str) -> bool {
        let state = self.state.lock().expect("voice runtime state poisoned");
        state.lifecycle != Lifecycle::Stopped && state.current_turn_id.as_deref() == Some(id)
    }

    fn finish_turn(&self, id: &str) -> bool {
        let mut state = self.state.lock().expect("voice runtime state poisoned");
        if let Some(utterance) = state.pending.remove(id) {
            self.segments.remove(&utterance);
        }
        if state.current_turn_id.as_deref() != Some(id) {
            return false;
        }
        state.current_turn_id = None;
        let changed = state.state != VoiceRuntimeState::Idle;
        state.state = VoiceRuntimeState::Idle;
        drop(state);
        if changed {
            self.notify_state(VoiceRuntimeState::Idle);
        }
        true
    }
}

/// 语音 turn 运行时。
pub struct VoiceTurnRuntime {
    inner: Arc<Inner>,
    text_session: Option<Arc<VoiceSessionContext>>,
}

impl Drop for VoiceTurnRuntime {
    fn drop(&mut self) {
        let _ = self.shutdown(false);
    }
}

impl VoiceTurnRuntime {
    /// 创建 runtime；注册 turn event sink。
    pub fn new(deps: VoiceTurnRuntimeDeps) -> Self {
        let text_session = deps.fc.map(|fc| {
            Arc::new(VoiceSessionContext {
                fc,
                max_tool_rounds: deps.max_tool_rounds.max(1),
                listener: deps.listener.clone(),
                summarizer: deps.summarizer,
            })
        });
        let registry = DuplexTurnRegistry::for_voice(DuplexTurnConfig {
            merge_window_ms: deps.config.merge_window_ms,
            // 语音没有后台 U* 的播报通道：窗口内合并，窗口外由 answer 的
            // “执行中”占位收尾，不把迟到结果发布成 background turn。
            late_result_policy: DuplexLateResultPolicy::Merge,
            // 新请求 reject 时恢复被它 supersede、尚未播报的老 turn。
            ..DuplexTurnConfig::default()
        });
        let inner = Arc::new(Inner {
            session_id: deps.session_id,
            registry,
            executor: deps.executor,
            segments: deps.segments,
            tts: deps.tts,
            interrupt_sink: deps.interrupt_sink,
            voice: deps.voice,
            asr: deps.asr,
            listener: deps.listener,
            config: deps.config,
            state: Mutex::new(RuntimeState::default()),
        });
        inner
            .registry
            .set_event_sink(Some(Arc::new(VoiceTurnEventSink {
                inner: Arc::downgrade(&inner),
            })));
        Self {
            inner,
            text_session,
        }
    }

    /// 启动 DVM 和 ASR，已启动时重复调用无副作用。
    ///
    /// # Errors
    /// 缺少 DVM 配置或任一端口启动失败时返回错误。
    pub fn start_session(&self) -> Result<(), BaseError> {
        if self
            .inner
            .state
            .lock()
            .expect("voice runtime state poisoned")
            .lifecycle
            == Lifecycle::Started
        {
            return Ok(());
        }
        if let Some(voice) = &self.inner.voice {
            let config = self.inner.config.duplex_config.clone().ok_or_else(|| {
                build_error(
                    StatusCode::Error,
                    "duplex_config is required when DVM is enabled",
                )
            })?;
            voice.start(config)?;
        }
        if let Some(asr) = &self.inner.asr {
            if let Err(error) = asr.start(self.inner.config.asr_config.clone()) {
                if let Some(voice) = &self.inner.voice {
                    let _ = voice.finish();
                }
                return Err(error);
            }
        }
        if let Some(session) = &self.text_session {
            registry::register_session(&self.inner.session_id, session);
        }
        self.inner
            .state
            .lock()
            .expect("voice runtime state poisoned")
            .lifecycle = Lifecycle::Started;
        self.inner.set_state(VoiceRuntimeState::Listening);
        Ok(())
    }

    /// 取消在途轮次并清空音频。重复停止安全，再次送音频前应重新启动。
    ///
    /// # Errors
    /// 返回第一个端口停止错误，其余端口仍会尝试关闭。
    pub fn stop_session(&self) -> Result<(), BaseError> {
        self.shutdown(true)
    }

    fn shutdown(&self, notify: bool) -> Result<(), BaseError> {
        let (started, changed) = {
            let mut state = self
                .inner
                .state
                .lock()
                .expect("voice runtime state poisoned");
            if state.lifecycle == Lifecycle::Stopped {
                return Ok(());
            }
            let started = state.lifecycle == Lifecycle::Started;
            let changed = state.state != VoiceRuntimeState::Idle;
            state.lifecycle = Lifecycle::Stopped;
            state.current_turn_id = None;
            state.barge_candidate = false;
            state.state = VoiceRuntimeState::Idle;
            state.audio.clear();
            self.inner
                .registry
                .stop_voice_session(&self.inner.session_id);
            for (_, utterance) in state.pending.drain() {
                self.inner.segments.remove(&utterance);
            }
            (started, changed)
        };
        if started || changed {
            merge_window_clear_session(&self.inner.session_id);
        }
        if let Some(session) = &self.text_session {
            registry::clear_session(&self.inner.session_id, session);
        }
        let mut result = Ok(());
        if started {
            if let Some(asr) = &self.inner.asr {
                result = result.and(asr.stop());
            }
            if let Some(voice) = &self.inner.voice {
                result = result.and(voice.finish());
            }
        }
        if started || changed {
            result = result.and(self.inner.tts.stop());
        }
        if changed && notify {
            self.inner.notify_state(VoiceRuntimeState::Idle);
        }
        result
    }

    /// 缓存一帧 PCM16 并发送给语音和识别端口。
    ///
    /// # Errors
    /// 会话已停止、采样格式无效或中途变化、端口写入失败时返回错误。
    pub fn on_audio_frame(&self, frame: &AudioFrame) -> Result<(), BaseError> {
        self.inner.append_audio(frame)?;
        if let Some(voice) = &self.inner.voice {
            voice.push_audio(frame)?;
        }
        if let Some(asr) = &self.inner.asr {
            asr.push_audio(frame)?;
        }
        Ok(())
    }

    /// ASR 检测到新的语音段；保留 300ms 预卷，丢弃更早的 TTS 回声/静音。
    pub fn on_asr_speech_started(&self) {
        self.inner.trim_audio_to_ms(300);
    }

    /// 正常输入在 Tokio 环境中冻结音频并启动前台轮次。新语音段拒识只清空本次录音。
    /// 正常输入的标识必须非空，且不能复用仍在处理的标识。标识冲突时保留缓冲中的录音。
    ///
    /// # Errors
    /// 会话已停止、语音段无效、标识冲突、缺少 Tokio 运行时或轮次注册失败时返回错误。
    pub fn on_asr_final(&self, event: AsrFinal) -> Result<(), BaseError> {
        let mut state = self
            .inner
            .state
            .lock()
            .expect("voice runtime state poisoned");
        if state.lifecycle == Lifecycle::Stopped {
            return Err(build_error(StatusCode::Error, "voice session is stopped"));
        }
        // 旧回调可能在下一句录音开始后重到。校验标识之前不能清空或取走当前录音。
        let id = event.utterance_id.trim();
        let rejected = matches!(event.rejection, Some(AsrRejection::Reject { .. }));
        if (!rejected && id.is_empty()) || state.pending.values().any(|pending| pending == id) {
            return Err(build_error(
                StatusCode::Error,
                "empty or duplicate utterance_id",
            ));
        }
        if rejected {
            state.audio.clear();
            state.barge_candidate = false;
            drop(state);
            if let Some(listener) = &self.inner.listener {
                listener.on_reject("", "asr_prefilter");
            }
            return Ok(());
        }
        tokio::runtime::Handle::try_current()
            .map_err(|_| build_error(StatusCode::Error, "voice turn requires a Tokio runtime"))?;
        let segment = AudioSegment::new(
            std::mem::take(&mut state.audio),
            state.buffer_sample_rate_hz,
            state.buffer_channels,
        );
        validate_audio_segment(&segment)?;
        let message = json!({"utterance_id":id,"transcript":event.text,"audio_format":"wav"});
        let mut request = DuplexTurnStartRequest::new(self.inner.session_id.clone(), message);
        request.kind = TurnKind::Foreground;
        self.inner.segments.put(id, segment);
        // 在首个异步回调读取状态前发布本轮归属，注册失败则同步回收音频。
        let snapshot = self
            .inner
            .registry
            .start_turn(Arc::clone(&self.inner.executor), request)
            .inspect_err(|_| {
                // 注册失败时没有执行器接管音频，允许宿主修复请求后重试。
                if let Some(segment) = self.inner.segments.take(id) {
                    state.audio = segment.pcm16;
                }
            })?;
        state
            .pending
            .insert(snapshot.turn_id.clone(), id.to_owned());
        state.current_turn_id = Some(snapshot.turn_id);
        state.barge_candidate = false;
        let changed = state.state != VoiceRuntimeState::Thinking;
        state.state = VoiceRuntimeState::Thinking;
        drop(state);
        if changed {
            self.inner.notify_state(VoiceRuntimeState::Thinking);
        }
        Ok(())
    }

    /// DVM 声学状态；`interrupt` 只作为候选，不直接取消 turn。
    pub fn on_voice_state(&self, state: VoiceState) {
        let mut guard = self
            .inner
            .state
            .lock()
            .expect("voice runtime state poisoned");
        if guard.lifecycle == Lifecycle::Stopped {
            return;
        }
        guard.barge_candidate = state == VoiceState::Interrupt;
        drop(guard);
        match state {
            VoiceState::Interrupt => {
                // interrupt 只是候选：reject 不能打断旧 TTS。真正停播由
                // FC accept（首个 A 或 answer）触发。
            }
            VoiceState::Speak => self.inner.set_state(VoiceRuntimeState::Speaking),
            VoiceState::Listen | VoiceState::Idle => {
                if self
                    .inner
                    .state
                    .lock()
                    .expect("voice runtime state poisoned")
                    .current_turn_id
                    .is_none()
                {
                    self.inner.set_state(VoiceRuntimeState::Listening);
                }
            }
        }
    }

    /// 当前状态（测试/UI）。
    pub fn state(&self) -> VoiceRuntimeState {
        self.inner
            .state
            .lock()
            .expect("voice runtime state poisoned")
            .state
    }
}

struct VoiceTurnEventSink {
    inner: Weak<Inner>,
}

#[async_trait]
impl DuplexTurnEventSink for VoiceTurnEventSink {
    async fn emit(&self, event: Value) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
        let turn_id = event
            .get("turnId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        match kind {
            "TURN_MERGED" if inner.current(&turn_id) => {
                inner.handle_turn_merged(&turn_id, &event).await;
            }
            "TURN_COMPLETED" | "TURN_CANCELLED" | "TURN_SUPERSEDED" => {
                inner.finish_turn(&turn_id);
            }
            "TURN_FAILED" if inner.finish_turn(&turn_id) => {
                let message = event
                    .get("payload")
                    .and_then(|payload| payload.get("error"))
                    .and_then(|error| error.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("voice turn failed");
                inner.notify_error(message);
            }
            _ => {}
        }
    }
}

impl Inner {
    async fn handle_turn_merged(&self, turn_id: &str, event: &Value) {
        let payload = event.get("payload").unwrap_or(&Value::Null);
        if payload
            .get("suppressed")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return;
        }
        let background = payload
            .get("background")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let output = payload.get("output").unwrap_or(&Value::Null);
        let outcome = output.get("outcome").and_then(Value::as_str).unwrap_or("");
        match outcome {
            "reject" => {
                let reason = output
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("fc_reject");
                if let Some(listener) = &self.listener {
                    listener.on_reject(turn_id, reason);
                }
                // 恢复旧轮可能同步补发已完成的回答，须在回调前先切换归属。
                if let Some(old) = self.registry.superseded_turn_id(turn_id) {
                    {
                        let mut state = self.state.lock().expect("voice runtime state poisoned");
                        if state.current_turn_id.as_deref() != Some(turn_id) {
                            return;
                        }
                        state.current_turn_id = Some(old.clone());
                    }
                    if self
                        .registry
                        .release_superseded_turn(&self.session_id, turn_id)
                        .await
                        .is_none()
                    {
                        self.finish_turn(&old);
                    }
                }
            }
            "answer" => {
                let text = output.get("text").and_then(Value::as_str).unwrap_or("");
                if text.trim().is_empty() {
                    self.notify_error("voice turn produced an empty answer");
                    return;
                }
                if text.trim() == crate::duplexagent::voice::registry::VOICE_REJECT_SENTINEL {
                    // handoff 文本轮走 FC 兜底时，FC 可能返回 reject；静默，
                    // 不把 sentinel 当播报文本。
                    if let Some(listener) = &self.listener {
                        listener.on_reject(turn_id, "fc_reject");
                    }
                    self.set_state(VoiceRuntimeState::Idle);
                    return;
                }
                if contains_compact_tool_call(text) {
                    // 工具调用原文只允许走 ToolCalls 分支，不能被 TTS 或 DVM feed。
                    self.notify_error(format!(
                        "voice turn leaked a compact tool call as answer: {text}"
                    ));
                    return;
                }
                if !background {
                    let _ = self.tts.stop();
                    self.interrupt_sink
                        .on_interrupt(&self.session_id, "fc_accept");
                }
                if let Err(error) = self.tts.speak(text) {
                    self.notify_error(error.message().to_string());
                }
                if let Some(voice) = &self.voice {
                    if let Err(error) = voice.feed_text(text) {
                        self.notify_error(error.message().to_string());
                    }
                }
                if let Some(listener) = &self.listener {
                    listener.on_reply(turn_id, text);
                }
                if self.current(turn_id) {
                    self.set_state(VoiceRuntimeState::Speaking);
                }
            }
            "error" => {
                let reason = output
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("voice turn error");
                self.notify_error(reason);
            }
            _ => {
                self.notify_error(format!("unknown voice turn outcome: {outcome}"));
            }
        }
    }
}

/// 测试/宿主可用的空 listener。
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopVoiceTurnListener;

impl VoiceTurnListener for NoopVoiceTurnListener {}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::sync::mpsc as tokio_mpsc;

    use crate::duplexagent::voice::{
        AudioFcPort, AudioFcRequest, AudioFormat, AudioFrame, AudioSegmentStore, FcOutcome,
        FcStreamSink, InMemoryAudioSegmentStore, TextFcRequest, TextFcRound, TtsPort, VoiceResult,
        VoiceToolExecutor, VoiceToolResult,
    };
    use crate::models::tool_call::ToolCall;
    use crate::runner::duplex_turns::DuplexTurnContext;

    use super::*;

    struct MockVoice {
        frames: Mutex<Vec<AudioFrame>>,
        fed_texts: Mutex<Vec<String>>,
    }

    impl MockVoice {
        fn new() -> Self {
            Self {
                frames: Mutex::new(Vec::new()),
                fed_texts: Mutex::new(Vec::new()),
            }
        }
    }

    impl DuplexVoicePort for MockVoice {
        fn start(&self, _config: DuplexVoiceConfig) -> VoiceResult<()> {
            Ok(())
        }

        fn push_audio(&self, frame: &AudioFrame) -> VoiceResult<()> {
            self.frames.lock().unwrap().push(frame.clone());
            Ok(())
        }

        fn feed_text(&self, text: &str) -> VoiceResult<()> {
            self.fed_texts.lock().unwrap().push(text.to_string());
            Ok(())
        }

        fn stop_text_feed(&self) -> VoiceResult<()> {
            Ok(())
        }

        fn finish(&self) -> VoiceResult<()> {
            Ok(())
        }

        fn status(&self) -> VoiceResult<crate::duplexagent::voice::VoiceSessionStatus> {
            Ok(crate::duplexagent::voice::VoiceSessionStatus::default())
        }
    }

    struct MockAsr {
        frames: Mutex<Vec<AudioFrame>>,
    }

    impl AsrPort for MockAsr {
        fn start(&self, _config: AsrConfig) -> VoiceResult<()> {
            Ok(())
        }

        fn push_audio(&self, frame: &AudioFrame) -> VoiceResult<()> {
            self.frames.lock().unwrap().push(frame.clone());
            Ok(())
        }

        fn stop(&self) -> VoiceResult<()> {
            Ok(())
        }
    }

    struct MockTts {
        spoken: Mutex<Vec<String>>,
        stops: AtomicUsize,
    }

    impl TtsPort for MockTts {
        fn speak(&self, text: &str) -> VoiceResult<()> {
            self.spoken.lock().unwrap().push(text.to_string());
            Ok(())
        }

        fn stop(&self) -> VoiceResult<()> {
            self.stops.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    struct NullFcSink;

    impl FcStreamSink for NullFcSink {}

    struct TestExecutor {
        fc: Arc<MockFc>,
        tools: Arc<MockTools>,
        segments: Arc<dyn AudioSegmentStore>,
    }

    impl TestExecutor {
        fn new(
            fc: Arc<MockFc>,
            tools: Arc<MockTools>,
            segments: Arc<dyn AudioSegmentStore>,
        ) -> Self {
            Self {
                fc,
                tools,
                segments,
            }
        }
    }

    #[async_trait]
    impl DuplexTurnExecutor for TestExecutor {
        async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
            if !matches!(context.kind, TurnKind::Foreground) {
                return Ok(json!({"outcome": "reject", "reason": "background"}));
            }
            let utterance_id = context
                .message
                .get("utterance_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let segment = self
                .segments
                .take(&utterance_id)
                .ok_or_else(|| build_error(StatusCode::Error, "missing audio segment"))?;
            let request = AudioFcRequest {
                session_id: context.session_id.clone(),
                utterance_id,
                transcript: context
                    .message
                    .get("transcript")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                audio: segment,
                format: AudioFormat::Wav,
                history: Vec::new(),
                merged_tool_results: Vec::new(),
                prompt_version: "v1".to_string(),
            };
            match self.fc.infer_audio(request, &NullFcSink).await? {
                FcOutcome::Reject { reason } => Ok(json!({"outcome": "reject", "reason": reason})),
                FcOutcome::Answer { text } => Ok(json!({"outcome": "answer", "text": text})),
                FcOutcome::Error { reason } => Err(build_error(StatusCode::Error, reason)),
                FcOutcome::ToolCalls { calls } => {
                    let results = self
                        .tools
                        .execute_tools(&context.session_id, &context.turn_id, &calls)
                        .await?;
                    let request = TextFcRequest {
                        session_id: context.session_id.clone(),
                        turn_id: context.turn_id.clone(),
                        history: Vec::new(),
                        rounds: vec![TextFcRound {
                            tool_calls: calls,
                            tool_results: results,
                        }],
                        final_answer: false,
                    };
                    match self.fc.infer_text(request, &NullFcSink).await? {
                        FcOutcome::Answer { text } => {
                            Ok(json!({"outcome": "answer", "text": text}))
                        }
                        FcOutcome::Reject { reason } => {
                            Ok(json!({"outcome": "reject", "reason": reason}))
                        }
                        other => Err(build_error(
                            StatusCode::Error,
                            format!("unexpected text outcome: {other:?}"),
                        )),
                    }
                }
            }
        }

        async fn send_input(
            &self,
            _context: &DuplexTurnContext,
            _message: Value,
        ) -> Result<(), BaseError> {
            Ok(())
        }
    }

    struct MockInterruptSink {
        count: AtomicUsize,
    }

    impl VoiceInterruptSink for MockInterruptSink {
        fn on_interrupt(&self, _session_id: &str, _reason: &str) {
            self.count.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct MockFc {
        audio_outcome: FcOutcome,
        final_text: String,
        audio_calls: AtomicUsize,
        last_audio: Mutex<Vec<u8>>,
        held: Mutex<Option<tokio::sync::oneshot::Receiver<FcOutcome>>>,
        entered: tokio::sync::Notify,
    }

    #[async_trait]
    impl AudioFcPort for MockFc {
        async fn infer_audio(
            &self,
            request: AudioFcRequest,
            _sink: &dyn FcStreamSink,
        ) -> VoiceResult<FcOutcome> {
            self.audio_calls.fetch_add(1, Ordering::SeqCst);
            *self.last_audio.lock().unwrap() = request.audio.pcm16;
            let held = self.held.lock().unwrap().take();
            if let Some(held) = held {
                self.entered.notify_one();
                return Ok(held.await.expect("release mock"));
            }
            Ok(self.audio_outcome.clone())
        }

        async fn infer_text(
            &self,
            _request: TextFcRequest,
            _sink: &dyn FcStreamSink,
        ) -> VoiceResult<FcOutcome> {
            Ok(FcOutcome::Answer {
                text: self.final_text.clone(),
            })
        }
    }

    struct MockTools;

    #[async_trait]
    impl VoiceToolExecutor for MockTools {
        async fn execute_tools(
            &self,
            _session_id: &str,
            _turn_id: &str,
            calls: &[ToolCall],
        ) -> VoiceResult<Vec<VoiceToolResult>> {
            Ok(calls
                .iter()
                .map(|call| VoiceToolResult {
                    call_id: call.id.clone().unwrap_or_default(),
                    name: call.name.clone(),
                    output: "{\"success\":true}".to_string(),
                })
                .collect())
        }
    }

    struct RecordingListener {
        events: tokio_mpsc::UnboundedSender<String>,
        replies: Mutex<Vec<(String, String)>>,
        rejects: Mutex<Vec<(String, String)>>,
        errors: Mutex<Vec<String>>,
    }

    impl RecordingListener {
        fn new(events: tokio_mpsc::UnboundedSender<String>) -> Self {
            Self {
                events,
                replies: Mutex::new(Vec::new()),
                rejects: Mutex::new(Vec::new()),
                errors: Mutex::new(Vec::new()),
            }
        }
    }

    impl VoiceTurnListener for RecordingListener {
        fn on_reply(&self, turn_id: &str, text: &str) {
            self.replies
                .lock()
                .unwrap()
                .push((turn_id.to_string(), text.to_string()));
            let _ = self.events.send(format!("reply:{text}"));
        }

        fn on_reject(&self, turn_id: &str, reason: &str) {
            self.rejects
                .lock()
                .unwrap()
                .push((turn_id.to_string(), reason.to_string()));
            let _ = self.events.send(format!("reject:{reason}"));
        }

        fn on_error(&self, message: &str) {
            self.errors.lock().unwrap().push(message.to_string());
            let _ = self.events.send(format!("error:{message}"));
        }
    }

    fn frame() -> AudioFrame {
        // 240 ms @ 16 kHz mono, enough for `validate_audio_segment`.
        AudioFrame::new(vec![0u8; 3_840 * 2], 16_000, 1)
    }

    fn listener_with_channel() -> (
        Arc<RecordingListener>,
        tokio_mpsc::UnboundedReceiver<String>,
    ) {
        let (tx, rx) = tokio_mpsc::unbounded_channel();
        (Arc::new(RecordingListener::new(tx)), rx)
    }

    fn runtime_with(
        audio_outcome: FcOutcome,
        final_text: &str,
        listener: Arc<RecordingListener>,
    ) -> (
        VoiceTurnRuntime,
        Arc<MockVoice>,
        Arc<MockAsr>,
        Arc<MockTts>,
        Arc<MockInterruptSink>,
        Arc<MockFc>,
    ) {
        let fc = Arc::new(MockFc {
            audio_outcome,
            final_text: final_text.to_string(),
            audio_calls: AtomicUsize::new(0),
            last_audio: Mutex::new(Vec::new()),
            held: Mutex::new(None),
            entered: tokio::sync::Notify::new(),
        });
        let segments: Arc<dyn AudioSegmentStore> = Arc::new(InMemoryAudioSegmentStore::default());
        let executor = Arc::new(TestExecutor::new(
            fc.clone(),
            Arc::new(MockTools),
            Arc::clone(&segments),
        ));
        let voice = Arc::new(MockVoice::new());
        let asr = Arc::new(MockAsr {
            frames: Mutex::new(Vec::new()),
        });
        let tts = Arc::new(MockTts {
            spoken: Mutex::new(Vec::new()),
            stops: AtomicUsize::new(0),
        });
        let interrupt_sink = Arc::new(MockInterruptSink {
            count: AtomicUsize::new(0),
        });
        let runtime = VoiceTurnRuntime::new(VoiceTurnRuntimeDeps {
            session_id: uuid::Uuid::new_v4().to_string(),
            executor: executor.clone(),
            segments,
            tts: tts.clone(),
            interrupt_sink: interrupt_sink.clone(),
            voice: Some(voice.clone()),
            asr: Some(asr.clone()),
            listener: Some(listener),
            summarizer: None,
            fc: Some(fc.clone()),
            max_tool_rounds: 3,
            config: VoiceTurnRuntimeConfig {
                duplex_config: Some(DuplexVoiceConfig {
                    endpoint: "wss://localhost/voice".into(),
                    token: None,
                    sample_rate_hz: 16000,
                    frame_ms: 20,
                }),
                ..Default::default()
            },
        });
        (runtime, voice, asr, tts, interrupt_sink, fc)
    }

    async fn wait_event(rx: &mut tokio_mpsc::UnboundedReceiver<String>) -> String {
        tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("voice turn should emit a listener event")
            .expect("listener channel closed")
    }

    #[tokio::test]
    async fn answer_speaks_feeds_dvm_and_notifies_listener() {
        let (listener, mut rx) = listener_with_channel();
        let (runtime, voice, _asr, tts, interrupt_sink, _fc) = runtime_with(
            FcOutcome::Answer {
                text: "好的，已调到24度".to_string(),
            },
            "",
            listener.clone(),
        );

        runtime.on_audio_frame(&frame()).expect("push frame");
        runtime
            .on_asr_final(AsrFinal {
                utterance_id: "u1".to_string(),
                text: "把空调调到24度".to_string(),
                rejection: None,
            })
            .expect("asr final");

        assert_eq!(wait_event(&mut rx).await, "reply:好的，已调到24度");
        assert_eq!(
            tts.spoken.lock().unwrap().as_slice(),
            &["好的，已调到24度".to_string()]
        );
        assert_eq!(
            voice.fed_texts.lock().unwrap().as_slice(),
            &["好的，已调到24度".to_string()]
        );
        assert_eq!(tts.stops.load(Ordering::SeqCst), 1);
        assert_eq!(interrupt_sink.count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn dvm_interrupt_does_not_stop_tts() {
        let (listener, _rx) = listener_with_channel();
        let (runtime, _voice, _asr, tts, interrupt_sink, _fc) = runtime_with(
            FcOutcome::Answer {
                text: "好的".to_string(),
            },
            "",
            listener,
        );

        runtime.on_voice_state(VoiceState::Interrupt);

        // interrupt 只是候选；reject 不能打断旧 TTS。
        assert_eq!(tts.stops.load(Ordering::SeqCst), 0);
        assert_eq!(interrupt_sink.count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn reject_is_silent_keepalive_without_tts_or_feed() {
        let (listener, mut rx) = listener_with_channel();
        let (runtime, voice, _asr, tts, interrupt_sink, _fc) = runtime_with(
            FcOutcome::Reject {
                reason: "noise".to_string(),
            },
            "",
            listener.clone(),
        );

        runtime.on_audio_frame(&frame()).expect("push frame");
        runtime
            .on_asr_final(AsrFinal {
                utterance_id: "u1".to_string(),
                text: "".to_string(),
                rejection: None,
            })
            .expect("asr final");

        assert_eq!(wait_event(&mut rx).await, "reject:noise");
        assert!(tts.spoken.lock().unwrap().is_empty());
        assert!(voice.fed_texts.lock().unwrap().is_empty());
        assert_eq!(tts.stops.load(Ordering::SeqCst), 0);
        assert_eq!(interrupt_sink.count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn asr_prefilter_skips_fc_and_tts() {
        let (listener, mut rx) = listener_with_channel();
        let (runtime, voice, _asr, tts, _interrupt_sink, fc) = runtime_with(
            FcOutcome::Answer {
                text: "不应该播报".to_string(),
            },
            "",
            listener,
        );

        runtime
            .on_asr_final(AsrFinal {
                utterance_id: "u1".to_string(),
                text: "x".to_string(),
                rejection: Some(AsrRejection::Reject { confidence: None }),
            })
            .expect("asr final");

        assert_eq!(wait_event(&mut rx).await, "reject:asr_prefilter");
        assert_eq!(fc.audio_calls.load(Ordering::SeqCst), 0);
        assert!(tts.spoken.lock().unwrap().is_empty());
        assert!(voice.fed_texts.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn audio_frame_is_fanned_out_to_dvm_and_asr() {
        let (listener, _rx) = listener_with_channel();
        let (runtime, voice, asr, _tts, _interrupt_sink, _fc) = runtime_with(
            FcOutcome::Reject {
                reason: "x".to_string(),
            },
            "",
            listener,
        );

        let frame = frame();
        runtime.on_audio_frame(&frame).expect("push frame");
        assert_eq!(voice.frames.lock().unwrap().as_slice(), &[frame.clone()]);
        assert_eq!(asr.frames.lock().unwrap().as_slice(), &[frame]);
    }

    #[tokio::test]
    async fn tool_calls_return_merged_answer_to_tts_and_dvm() {
        let (listener, mut rx) = listener_with_channel();
        let (runtime, voice, _asr, tts, _interrupt_sink, _fc) = runtime_with(
            FcOutcome::ToolCalls {
                calls: vec![ToolCall::new("c1", "setVolume", "{\"value\":5}")],
            },
            "好的，已调到24度",
            listener.clone(),
        );

        runtime.on_audio_frame(&frame()).expect("push frame");
        runtime
            .on_asr_final(AsrFinal {
                utterance_id: "u1".to_string(),
                text: "把空调调到24度".to_string(),
                rejection: None,
            })
            .expect("asr final");

        assert_eq!(wait_event(&mut rx).await, "reply:好的，已调到24度");
        assert_eq!(
            tts.spoken.lock().unwrap().as_slice(),
            &["好的，已调到24度".to_string()]
        );
        assert_eq!(
            voice.fed_texts.lock().unwrap().as_slice(),
            &["好的，已调到24度".to_string()]
        );
        // 首个 A 表示 FC accept，应停旧 TTS。
        assert!(tts.stops.load(Ordering::SeqCst) >= 1);
    }

    fn utterance(id: &str) -> AsrFinal {
        AsrFinal {
            utterance_id: id.into(),
            text: id.into(),
            rejection: None,
        }
    }

    #[tokio::test]
    async fn stopping_skips_queued_audio_and_clears_unfinished_recording_before_restart() {
        let (listener, mut rx) = listener_with_channel();
        let (runtime, _, _, tts, _, fc) = runtime_with(
            FcOutcome::Answer {
                text: "新回答".into(),
            },
            "",
            listener,
        );
        runtime.start_session().unwrap();
        for id in ["one", "two", "three"] {
            runtime.on_audio_frame(&frame()).unwrap();
            runtime.on_asr_final(utterance(id)).unwrap();
        }
        runtime.on_audio_frame(&frame()).unwrap();
        runtime.stop_session().unwrap();
        runtime.stop_session().unwrap();
        assert!(runtime.on_audio_frame(&frame()).is_err());
        assert_eq!(runtime.state(), VoiceRuntimeState::Idle);
        assert_eq!(tts.stops.load(Ordering::SeqCst), 1);
        for id in ["one", "two", "three"] {
            assert!(runtime.inner.segments.take(id).is_none());
        }
        runtime.start_session().unwrap();
        assert!(runtime.on_asr_final(utterance("missing")).is_err());
        runtime.on_audio_frame(&frame()).unwrap();
        runtime.on_asr_final(utterance("one")).unwrap();
        assert_eq!(wait_event(&mut rx).await, "reply:新回答");
        assert!(rx.try_recv().is_err());
        assert_eq!(fc.audio_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn stopped_inflight_audio_cannot_publish_a_late_answer() {
        let (listener, mut rx) = listener_with_channel();
        let (runtime, voice, _, tts, _, fc) = runtime_with(
            FcOutcome::Answer {
                text: "新回答".into(),
            },
            "",
            listener,
        );
        let (mut release, held) = tokio::sync::oneshot::channel();
        *fc.held.lock().unwrap() = Some(held);
        runtime.start_session().unwrap();
        runtime.on_audio_frame(&frame()).unwrap();
        runtime.on_asr_final(utterance("one")).unwrap();
        tokio::time::timeout(Duration::from_secs(2), fc.entered.notified())
            .await
            .unwrap();
        runtime.stop_session().unwrap();
        tokio::time::timeout(Duration::from_secs(2), release.closed())
            .await
            .unwrap();
        assert_eq!(runtime.state(), VoiceRuntimeState::Idle);
        assert!(tts.spoken.lock().unwrap().is_empty());
        assert!(voice.fed_texts.lock().unwrap().is_empty());
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn rejected_barge_in_restores_the_old_speaker() {
        let (listener, mut rx) = listener_with_channel();
        let (runtime, _, _, tts, _, fc) = runtime_with(
            FcOutcome::Reject {
                reason: "noise".into(),
            },
            "",
            listener,
        );
        let (release, held) = tokio::sync::oneshot::channel();
        *fc.held.lock().unwrap() = Some(held);
        runtime.on_audio_frame(&frame()).unwrap();
        runtime.on_asr_final(utterance("one")).unwrap();
        tokio::time::timeout(Duration::from_secs(2), fc.entered.notified())
            .await
            .unwrap();
        runtime.on_voice_state(VoiceState::Interrupt);
        runtime
            .on_asr_final(AsrFinal {
                rejection: Some(AsrRejection::Reject { confidence: None }),
                ..utterance("prefilter")
            })
            .unwrap();
        assert_eq!(wait_event(&mut rx).await, "reject:asr_prefilter");
        assert_eq!(runtime.state(), VoiceRuntimeState::Thinking);
        runtime.on_audio_frame(&frame()).unwrap();
        runtime.on_asr_final(utterance("two")).unwrap();
        assert_eq!(wait_event(&mut rx).await, "reject:noise");
        assert_eq!(runtime.state(), VoiceRuntimeState::Thinking);
        assert_eq!(tts.stops.load(Ordering::SeqCst), 0);
        release
            .send(FcOutcome::Answer {
                text: "原回答".into(),
            })
            .unwrap();
        assert_eq!(wait_event(&mut rx).await, "reply:原回答");
        assert_eq!(tts.spoken.lock().unwrap().len(), 1);
    }

    #[test]
    fn missing_runtime_does_not_consume_buffered_pcm() {
        let (listener, _) = listener_with_channel();
        let (runtime, _, _, _, _, _) = runtime_with(
            FcOutcome::Reject {
                reason: "unused".into(),
            },
            "",
            listener,
        );
        let input = frame();
        runtime.on_audio_frame(&input).unwrap();
        let error = runtime.on_asr_final(utterance("one")).unwrap_err();
        assert!(error.to_string().contains("Tokio runtime"));
        assert_eq!(runtime.inner.state.lock().unwrap().audio, input.pcm16);
    }

    #[tokio::test]
    async fn duplicate_asr_callback_preserves_the_next_utterance() {
        let (listener, mut rx) = listener_with_channel();
        let (runtime, _, _, _, _, fc) = runtime_with(
            FcOutcome::Answer {
                text: "第二句".into(),
            },
            "",
            listener,
        );
        let (release, held) = tokio::sync::oneshot::channel();
        *fc.held.lock().unwrap() = Some(held);
        runtime.start_session().unwrap();
        runtime.on_audio_frame(&frame()).unwrap();
        runtime.on_asr_final(utterance("one")).unwrap();
        tokio::time::timeout(Duration::from_secs(2), fc.entered.notified())
            .await
            .unwrap();

        let next = AudioFrame::new(vec![1, 2, 3, 4], 16_000, 1);
        runtime.on_audio_frame(&next).unwrap();
        assert!(runtime.on_asr_final(utterance(" one ")).is_err());
        assert!(runtime.on_asr_final(utterance(" ")).is_err());
        assert!(runtime
            .on_asr_final(AsrFinal {
                rejection: Some(AsrRejection::Reject { confidence: None }),
                ..utterance("one")
            })
            .is_err());
        release
            .send(FcOutcome::Answer {
                text: "第一句".into(),
            })
            .unwrap();
        assert_eq!(wait_event(&mut rx).await, "reply:第一句");
        runtime.on_asr_final(utterance("two")).unwrap();
        assert_eq!(wait_event(&mut rx).await, "reply:第二句");
        assert_eq!(fc.audio_calls.load(Ordering::SeqCst), 2);
        assert_eq!(*fc.last_audio.lock().unwrap(), next.pcm16);
    }

    #[tokio::test]
    async fn invalid_or_mixed_pcm_does_not_corrupt_valid_audio() {
        let (listener, _) = listener_with_channel();
        let (runtime, _, asr, _, _, _) = runtime_with(
            FcOutcome::Reject {
                reason: "noise".into(),
            },
            "",
            listener,
        );
        assert!(runtime
            .on_audio_frame(&AudioFrame::new(vec![0; 2], 16000, 2))
            .is_err());
        runtime.on_audio_frame(&frame()).unwrap();
        assert!(runtime
            .on_audio_frame(&AudioFrame::new(vec![0; 4], 8000, 1))
            .is_err());
        assert_eq!(asr.frames.lock().unwrap().len(), 1);
        assert_eq!(
            runtime.inner.state.lock().unwrap().audio.len(),
            frame().pcm16.len()
        );
    }
}
