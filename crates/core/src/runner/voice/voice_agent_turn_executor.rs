//! 将音频与识别文本绑定到同一轮输入。首轮使用音频 FC，工具结果续轮使用文本 FC。
//! 命中匹配器时由会话引擎选择答案，工具仍使用智能体已有的注册表。

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
use crate::duplexagent::voice::registry::{self, VoiceTurnContext, VOICE_REJECT_SENTINEL};
use crate::duplexagent::voice::{
    validate_audio_segment, AudioFcPort, AudioSegmentStore, VoiceToolResultSummarizer,
    VoiceTurnListener,
};
use crate::runner::duplex_agent_turns::{visible_text, SingleAgentTurnExecutor};
use crate::runner::duplex_turns::{
    DuplexTurnContext, DuplexTurnExecutor, SupersedeAck, SupersedeRequest, TurnCancelReason,
    TurnKind,
};

/// 走 controller/matcher/ReactLoop 的 voice turn 执行器。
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
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        if !matches!(context.kind, TurnKind::Foreground) {
            return Ok(json!({
                "outcome": "reject",
                "reason": "voice background turn unsupported",
            }));
        }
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
            Arc::clone(&voice_context),
            self.inner.invoke_with_inputs(&context, inputs),
        )
        .await?;

        if voice_context.answer_handed_off() {
            return Ok(json!({"outcome": "superseded"}));
        }
        if contains_reject_sentinel(&value) {
            return Ok(json!({
                "outcome": "reject",
                "reason": "fc_reject",
            }));
        }
        let Some(text) = visible_text(&value) else {
            return Err(build_error(
                StatusCode::Error,
                "voice turn produced no answer",
            ));
        };
        let text = if text.contains("Max iterations reached without completion") {
            // controller 的内部迭代上限兜底不能直接进 TTS。
            "操作没有完成，请再说一次".to_string()
        } else {
            text
        };
        if text.trim().is_empty() {
            return Err(build_error(
                StatusCode::Error,
                "voice turn produced an empty answer",
            ));
        }
        Ok(json!({
            "outcome": "answer",
            "text": text,
        }))
    }

    async fn send_input(
        &self,
        _context: &DuplexTurnContext,
        _message: Value,
    ) -> Result<(), BaseError> {
        Err(build_error(
            StatusCode::AgentTaskNotSupport,
            "voice turn does not support same-turn steer",
        ))
    }

    async fn supersede_turn(
        &self,
        context: &DuplexTurnContext,
        request: SupersedeRequest,
    ) -> Result<SupersedeAck, BaseError> {
        self.inner.supersede_turn(context, request).await
    }

    async fn cancel_turn(&self, context: &DuplexTurnContext, reason: TurnCancelReason) {
        self.inner.cancel_turn(context, reason).await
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::agent_base::agent_card::AgentCard;
    use crate::agent_base::react_config::ReActConfig;
    use crate::controller::task::Task;
    use crate::duplexagent::matcher::{MatchContext, MatchResult, TaskMatcher};
    use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
    use crate::duplexagent::voice::{
        AudioFcRequest, AudioSegment, FcOutcome, FcStreamSink, InMemoryAudioSegmentStore,
        TextFcRequest, VoiceResult,
    };
    use crate::models::tool_call::ToolCall;
    use crate::runner::duplex_agent_turns::prepare_single_agent_turn;
    use crate::runner::duplex_turns::{DuplexTurnContext, TurnKind};

    fn runtime_config() -> ReactRuntimeConfig {
        let mut rc = ReActConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        ReactRuntimeConfig::new(rc, "system prompt")
    }

    async fn agent() -> Arc<DuplexReActAgent> {
        DuplexReActAgent::new(
            AgentCard::new("voice-agent", "voice-agent", "voice test"),
            runtime_config(),
            None,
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
        DuplexTurnContext {
            turn_id: "t1".to_string(),
            session_id: session_id.to_string(),
            turn_session_id: session_id.to_string(),
            kind: TurnKind::Foreground,
            host_task_ids: Vec::new(),
            merge_window_ms: 4_000,
            message: json!({
                "utterance_id": "u1",
                "transcript": transcript,
            }),
        }
    }

    fn segments() -> Arc<InMemoryAudioSegmentStore> {
        let segments = Arc::new(InMemoryAudioSegmentStore::default());
        segments.put("u1", AudioSegment::new(vec![0; 3_840 * 2], 16_000, 1));
        segments
    }

    #[tokio::test]
    async fn voice_turn_uses_react_loop_and_reports_answer() {
        let agent = agent().await;
        prepare_single_agent_turn(&agent)
            .await
            .expect("rail registers");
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

    #[tokio::test]
    async fn voice_turn_waits_for_tool_result_and_text_answer() {
        use crate::agent_base::ability::ToolExecutionEntry;
        use crate::duplexagent::duplex_ability_manager::DuplexAgentToolDispatch;
        use crate::models::message::ToolMessage;
        use crate::session::session::Session;

        struct WindowTool;
        #[async_trait]
        impl DuplexAgentToolDispatch for WindowTool {
            async fn dispatch_agent_tool(
                &self,
                call: &ToolCall,
                session: Option<&Session>,
                _tag: Option<&str>,
            ) -> Option<ToolExecutionEntry> {
                assert_eq!(session.unwrap().get_session_id(), "voice-tools");
                assert_eq!(call.name, "window");
                Some(ToolExecutionEntry {
                    result: json!({"open":true}),
                    tool_message: Some(ToolMessage::new("w-1", r#"{"open":true}"#)),
                })
            }
        }

        let agent = agent().await;
        prepare_single_agent_turn(&agent).await.unwrap();
        let manager = agent.duplex_ability_manager();
        manager.add_agent_card(AgentCard::new("window", "window", "开窗"));
        manager.set_agent_dispatch(Some(Arc::new(WindowTool)));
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
        let engine = agent.context_engine();
        let pool = engine.lock().await;
        let messages = pool.get_context("voice-tools").unwrap().get_messages();
        assert_eq!(
            messages.iter().map(|m| m.role.as_str()).collect::<Vec<_>>(),
            ["user", "assistant", "tool", "assistant"]
        );
        assert_eq!(messages[2].tool_call_id.as_deref(), Some("w-1"));
        assert_eq!(messages[2].content, r#"{"open":true}"#);
        assert_eq!(messages[3].content, "车窗已打开");
    }

    struct QaMatcher {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl TaskMatcher for QaMatcher {
        fn get_priority(&self) -> i32 {
            0
        }

        fn get_matcher_id(&self) -> &str {
            "qa"
        }

        fn match_query(&self, query: &str, _context: &MatchContext) -> MatchResult {
            self.seen.lock().expect("seen").push(query.to_string());
            MatchResult::qa_matched("qa", 0, json!("暂不支持天气查询"))
        }

        fn build_tool_calls(
            &self,
            _result: &MatchResult,
            _context: &MatchContext,
            _task: &Task,
        ) -> Vec<ToolCall> {
            Vec::new()
        }
    }

    #[tokio::test]
    async fn matcher_sees_voice_transcript_and_qa_bypasses_fc() {
        let agent = agent().await;
        agent
            .controller()
            .config_arc()
            .write()
            .expect("config")
            .set_enable_parallel_coordination(true);
        let seen = Arc::new(Mutex::new(Vec::new()));
        agent.controller().add_matcher(Arc::new(QaMatcher {
            seen: Arc::clone(&seen),
        }));
        prepare_single_agent_turn(&agent)
            .await
            .expect("rail registers");
        struct NoToolCalls(std::sync::atomic::AtomicBool);
        impl VoiceTurnListener for NoToolCalls {
            fn on_tool_call(&self, _: &str, _: &[ToolCall]) {
                self.0.store(true, std::sync::atomic::Ordering::Release);
            }
        }
        let listener = Arc::new(NoToolCalls(std::sync::atomic::AtomicBool::new(false)));
        let fc = Arc::new(RecordingFc {
            audio_outcome: FcOutcome::ToolCalls {
                calls: vec![ToolCall::new("ignored", "candidate", "{}")],
            },
            ..RecordingFc::answer("未采纳的候选")
        });
        let executor = VoiceAgentTurnExecutor::new(Arc::clone(&agent), fc.clone(), segments(), 3)
            .with_listener(listener.clone());
        let output = executor
            .run_turn(context("s2", "今天天气怎么样"))
            .await
            .expect("voice turn");
        assert_eq!(output["outcome"], "answer");
        assert_eq!(output["text"], "暂不支持天气查询");
        assert!(!listener.0.load(std::sync::atomic::Ordering::Acquire));
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            ["今天天气怎么样".to_string()]
        );
        // matcher 与首轮音频 FC 并发；matcher 命中后 FC 即使已发出也会被丢弃。
        assert!(fc
            .calls
            .lock()
            .expect("calls")
            .iter()
            .all(|call| *call == "audio"));
    }

    struct NoMatchMatcher {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl TaskMatcher for NoMatchMatcher {
        fn get_priority(&self) -> i32 {
            1
        }

        fn get_matcher_id(&self) -> &str {
            "noop"
        }

        fn match_query(&self, query: &str, _context: &MatchContext) -> MatchResult {
            self.seen.lock().expect("seen").push(query.to_string());
            MatchResult::no_match("noop", 1)
        }

        fn build_tool_calls(
            &self,
            _result: &MatchResult,
            _context: &MatchContext,
            _task: &Task,
        ) -> Vec<ToolCall> {
            Vec::new()
        }
    }

    #[tokio::test]
    async fn no_match_matcher_races_audio_fc_in_parallel() {
        let agent = agent().await;
        agent
            .controller()
            .config_arc()
            .write()
            .expect("config")
            .set_enable_parallel_coordination(true);
        let seen = Arc::new(Mutex::new(Vec::new()));
        agent.controller().add_matcher(Arc::new(NoMatchMatcher {
            seen: Arc::clone(&seen),
        }));
        prepare_single_agent_turn(&agent)
            .await
            .expect("rail registers");
        let fc = Arc::new(RecordingFc::answer("首轮音频 FC 的回答"));
        let executor = VoiceAgentTurnExecutor::new(Arc::clone(&agent), fc.clone(), segments(), 3);
        let output = executor
            .run_turn(context("s3", "打开车窗"))
            .await
            .expect("voice turn");
        assert_eq!(output["outcome"], "answer");
        assert_eq!(output["text"], "首轮音频 FC 的回答");
        assert_eq!(
            seen.lock().expect("seen").as_slice(),
            ["打开车窗".to_string()]
        );
        // 并行路径下 speculative plan 直接走首轮音频 FC。
        assert_eq!(fc.calls.lock().expect("calls").as_slice(), ["audio"]);
    }
}
