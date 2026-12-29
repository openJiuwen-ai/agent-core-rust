//! 将确认的语音段绑定到当前会话输入，模型与工具执行由会话引擎驱动。
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::turns::{DuplexTurnContext, DuplexTurnExecutor, SingleAgentTurnExecutor};
use crate::duplexagent::voice::registry::{self, VoiceTurnContext, VOICE_REJECT_SENTINEL};
use crate::duplexagent::voice::{
    validate_audio_segment, AudioFcPort, AudioSegmentStore, VoiceToolResultSummarizer,
    VoiceTurnListener,
};
use crate::duplexagent::DuplexReActAgent;
/// 语音前台执行器，首轮使用音频推理，后续以文本和工具回执收尾。
pub struct VoiceAgentTurnExecutor {
    inner: SingleAgentTurnExecutor,
    fc: Arc<dyn AudioFcPort>,
    segments: Arc<dyn AudioSegmentStore>,
    max_tool_rounds: usize,
    listener: Option<Arc<dyn VoiceTurnListener>>,
    summarizer: Option<Arc<dyn VoiceToolResultSummarizer>>,
}

impl VoiceAgentTurnExecutor {
    /// 为存活的 `DuplexReActAgent` 创建 voice turn 执行器。
    pub fn new(
        agent: Arc<DuplexReActAgent>,
        fc: Arc<dyn AudioFcPort>,
        segments: Arc<dyn AudioSegmentStore>,
        max_tool_rounds: usize,
    ) -> Self {
        Self {
            inner: SingleAgentTurnExecutor::new(agent),
            fc,
            segments,
            max_tool_rounds: max_tool_rounds.max(1),
            listener: None,
            summarizer: None,
        }
    }

    /// 注入宿主监听，用于 FC 首次工具 accept 时 emit `TOOL_CALL`。
    pub fn with_listener(mut self, listener: Arc<dyn VoiceTurnListener>) -> Self {
        self.listener = Some(listener);
        self
    }

    /// 注入宿主工具结果模板；answer_after_tools 收尾时使用。
    pub fn with_summarizer(mut self, summarizer: Arc<dyn VoiceToolResultSummarizer>) -> Self {
        self.summarizer = Some(summarizer);
        self
    }

    pub(crate) fn spoken_answer(text: &str) -> Value {
        // 控制器的迭代上限提示不能原样进入 TTS。
        let text = if text.contains("Max iterations reached without completion") {
            "操作没有完成，请再说一次"
        } else {
            text
        };
        json!({"outcome": "answer", "text": text})
    }

    fn read_message(context: &DuplexTurnContext) -> Result<(String, String), BaseError> {
        let utterance_id = context
            .message
            .get("utterance_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| build_error(StatusCode::Error, "voice turn requires utterance_id"))?;
        let transcript = context
            .message
            .get("transcript")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok((utterance_id.to_string(), transcript))
    }
}

#[async_trait]
impl DuplexTurnExecutor for VoiceAgentTurnExecutor {
    fn configure_window(&self, wait_ms: u64, extend_ms: u64) -> Result<(), BaseError> {
        self.inner.configure_window(wait_ms, extend_ms)
    }

    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        let (utterance_id, transcript) = Self::read_message(&context)?;
        let audio = self.segments.take(&utterance_id).ok_or_else(|| {
            build_error(
                StatusCode::Error,
                format!("audio segment not found for utterance {utterance_id}"),
            )
        })?;
        validate_audio_segment(&audio)?;

        let mut voice_context = VoiceTurnContext::new(
            context.session_id.clone(),
            context.turn_id.clone(),
            utterance_id.clone(),
            transcript.clone(),
            audio,
            Arc::clone(&self.fc),
            self.max_tool_rounds,
        );
        if let Some(listener) = &self.listener {
            voice_context = voice_context.with_listener(Arc::clone(listener));
        }
        if let Some(summarizer) = &self.summarizer {
            voice_context = voice_context.with_summarizer(Arc::clone(summarizer));
        }
        let voice_context = Arc::new(voice_context);
        // 匹配器使用 ASR 文本，原始音频在本次调用的作用域内交给模型。
        let inputs = json!({
            "query": transcript,
            "conversation_id": context.session_id,
            "voice": true,
            "utterance_id": utterance_id,
        });
        let value = registry::with_turn(
            voice_context,
            self.inner.submit_with_inputs(&context, inputs),
        )
        .await?;

        if value["result_type"] == "cancelled" {
            return Ok(value);
        }
        if value["result_type"] == "reject" || contains_reject_sentinel(&value) {
            return Ok(json!({
                "outcome": "reject",
                "reason": "fc_reject",
            }));
        }
        if value["result_type"] == "answer"
            && (value.get("output").is_none() || value["output"] == "")
        {
            // 正文已由 on_sealed 交付，静默工具也走正常收尾。
            return Ok(Self::spoken_answer(""));
        }
        let Some(text) = visible_text(&value) else {
            return Err(build_error(
                StatusCode::Error,
                "voice turn produced no answer",
            ));
        };
        Ok(Self::spoken_answer(&text))
    }
}

fn contains_reject_sentinel(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains(VOICE_REJECT_SENTINEL),
        Value::Array(items) => items.iter().any(contains_reject_sentinel),
        Value::Object(map) => map.values().any(contains_reject_sentinel),
        _ => false,
    }
}

pub(crate) fn visible_text(value: &Value) -> Option<String> {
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
#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::agent_base::agent_card::AgentCard;
    use crate::agent_base::react_config::ReActConfig;
    use crate::duplexagent::react::ReactRuntimeConfig;
    use crate::duplexagent::voice::{
        AudioFcRequest, AudioSegment, FcOutcome, FcStreamSink, InMemoryAudioSegmentStore,
        TextFcRequest, VoiceResult,
    };
    use crate::models::tool_call::ToolCall;

    fn runtime_config() -> ReactRuntimeConfig {
        let mut rc = ReActConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        ReactRuntimeConfig::new(rc, "system prompt")
    }

    async fn agent() -> Arc<DuplexReActAgent> {
        DuplexReActAgent::new(
            AgentCard::new("voice-agent", "voice-agent", "voice test"),
            runtime_config(),
        )
        .await
        .expect("agent builds")
    }

    struct RecordingFc {
        calls: Mutex<Vec<&'static str>>,
        audio_outcome: FcOutcome,
        text_outcome: FcOutcome,
    }

    impl RecordingFc {
        fn answer(text: &str) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                audio_outcome: FcOutcome::Answer {
                    text: text.to_string(),
                },
                text_outcome: FcOutcome::Answer {
                    text: text.to_string(),
                },
            }
        }
    }

    #[async_trait]
    impl AudioFcPort for RecordingFc {
        async fn infer_audio(
            &self,
            _request: AudioFcRequest,
            _sink: &dyn FcStreamSink,
        ) -> VoiceResult<FcOutcome> {
            self.calls.lock().expect("calls").push("audio");
            Ok(self.audio_outcome.clone())
        }

        async fn infer_text(
            &self,
            _request: TextFcRequest,
            _sink: &dyn FcStreamSink,
        ) -> VoiceResult<FcOutcome> {
            self.calls.lock().expect("calls").push("text");
            Ok(self.text_outcome.clone())
        }
    }

    fn context(session_id: &str, transcript: &str) -> DuplexTurnContext {
        DuplexTurnContext::new(
            "t1",
            session_id,
            json!({
                "utterance_id": "u1",
                "transcript": transcript,
            }),
        )
    }

    fn segments() -> Arc<InMemoryAudioSegmentStore> {
        let segments = Arc::new(InMemoryAudioSegmentStore::default());
        segments.put("u1", AudioSegment::new(vec![0; 3_840 * 2], 16_000, 1));
        segments
    }

    #[tokio::test]
    async fn voice_turn_uses_session_engine_and_reports_answer() {
        let agent = agent().await;
        let fc = Arc::new(RecordingFc::answer("已打开车窗"));
        let executor = VoiceAgentTurnExecutor::new(Arc::clone(&agent), fc.clone(), segments(), 3);
        let output = executor
            .run_turn(context("s1", "打开车窗"))
            .await
            .expect("voice turn");
        assert_eq!(output["outcome"], "answer");
        assert_eq!(output["text"], "已打开车窗");
        assert_eq!(fc.calls.lock().expect("calls").as_slice(), ["audio"]);
    }

    #[cfg(feature = "tools-local")]
    #[tokio::test]
    async fn voice_turn_waits_for_tool_result_and_text_answer() {
        use crate::tools::{function::LocalFunction, tool_card::ToolCard};
        let agent = agent().await;
        let card = ToolCard::new("window", "window", "开窗");
        let tool = Arc::new(LocalFunction::new(card.clone(), |_| {
            Ok(json!({"open":true}))
        }));
        crate::runner::Runner::global()
            .write()
            .await
            .add_tool_with_tag(tool, agent.card().id());
        agent.add_tool_shared(card).await.unwrap();
        let mut fc = RecordingFc::answer("车窗已打开");
        fc.audio_outcome = FcOutcome::ToolCalls {
            calls: vec![ToolCall::new("w-1", "window", "{}")],
        };
        let fc = Arc::new(fc);
        let executor = VoiceAgentTurnExecutor::new(agent.clone(), fc.clone(), segments(), 3);
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            executor.run_turn(context("voice-tools", "打开车窗")),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(output["text"], "车窗已打开");
        assert_eq!(fc.calls.lock().unwrap().as_slice(), ["audio", "text"]);
        let messages = agent.voice_messages("voice-tools").await;
        assert_eq!(
            messages.iter().map(|m| m.role.as_str()).collect::<Vec<_>>(),
            ["user", "assistant", "tool", "assistant"]
        );
        assert_eq!(messages[2].tool_call_id.as_deref(), Some("w-1"));
        assert_eq!(messages[2].content, r#"{"open":true}"#);
        assert_eq!(messages[3].content, "车窗已打开");
    }

    #[tokio::test]
    async fn rejection_is_not_an_answer_or_a_committed_user_turn() {
        let agent = agent().await;
        let mut fc = RecordingFc::answer("不应播放");
        fc.audio_outcome = FcOutcome::Reject {
            reason: "noise".into(),
        };
        let executor = VoiceAgentTurnExecutor::new(agent.clone(), Arc::new(fc), segments(), 3);
        let output = executor.run_turn(context("noise", "噪声")).await.unwrap();
        assert_eq!(output["outcome"], "reject");
        assert!(agent.voice_messages("noise").await.is_empty());
    }
}
