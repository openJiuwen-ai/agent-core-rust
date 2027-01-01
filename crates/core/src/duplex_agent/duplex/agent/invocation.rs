//! 本地 Rail、模型、工具和输出共享的一次输入绑定。没有新的会话调度器。
use super::*;

pub(crate) type Delivery = Arc<dyn crate::duplexagent::turns::InputObserver>;

pub(super) struct InputPorts {
    pub(super) id: String,
    pub(super) session_id: String,
    pub(super) state: Arc<base::AgentState>,
    pub(super) cards: BTreeMap<String, ToolCard>,
    pub(super) hooks: Option<Arc<base::Invocation>>,
    pub(super) host_turn_id: String,
    pub(super) serial_tools: tokio::sync::Mutex<()>,
    pub(super) voice: Option<Arc<VoiceTurnContext>>,
    pub(super) voice_plan: OnceLock<Vec<ToolCall>>,
    pub(super) accepted: OnceLock<Answer>,
    pub(super) session: Session,
    pub(super) cancelled: CancellationToken,
    pub(super) endpoint: Arc<Endpoint>,
    pub(super) reply: Arc<LocalReply>,
}

impl InputPorts {
    pub(super) fn id(&self) -> &str {
        &self.id
    }
    pub(super) fn cancel(&self, reason: &str) {
        if !self.cancelled.is_cancelled() {
            self.cancelled.cancel();
            self.session.cancel_input(self.id(), reason);
        }
    }
}

pub(super) struct LocalReply {
    pub(super) observer: Option<Delivery>,
    pub(super) output: Option<mpsc::Sender<StreamFrame>>,
    pub(super) seq: AtomicU32,
    pub(super) answer: Mutex<String>,
    pub(super) interrupted: AtomicBool,
    pub(super) rejected_by: OnceLock<&'static str>,
    pub(super) cancelled: CancellationToken,
}

#[async_trait]
impl SessionObserver for LocalReply {
    async fn on_segment(&self, view: &View, seq: u64, delta: &str) -> PortResult<()> {
        if self.cancelled.is_cancelled() {
            return Ok(());
        }
        if let Some(observer) = &self.observer {
            observer.on_segment(view, seq, delta).await?;
        }
        if let Some(output) = &self.output {
            let index = self.seq.fetch_add(1, Ordering::AcqRel);
            let frame = OutputSchema::new(
                "llm_output",
                index,
                json!({"content":delta, "result_type":"answer"}),
            );
            output
                .send(StreamFrame::Raw(frame))
                .await
                .map_err(|_| PortError::invalid("stream closed"))?;
        }
        Ok(())
    }

    fn on_sealed(&self, view: &View, cursor: u64, reason: &str, text: &str) -> PortResult<()> {
        if reason == "INTERRUPTED" {
            self.interrupted.store(true, Ordering::Release);
        }
        if self.cancelled.is_cancelled() {
            return Ok(());
        }
        let has_tools = view
            .environment
            .get("committedToolCount")
            .is_some_and(|n| n != "0");
        if view.source == "U" && reason == "COMPLETE" && cursor == 0 && !has_tools {
            let matcher = view.environment.get("committedMatcher").map(String::as_str);
            let reason = if matcher == Some(context::REJECTOR) {
                context::REJECTOR
            } else {
                "fc_reject"
            };
            let _ = self.rejected_by.set(reason);
        }
        if let Some(observer) = &self.observer {
            // 持续会话的正文只沿端点交付。宿主自行决定是否展示过渡语、空段和后台答复。
            observer.on_sealed(view, cursor, reason, text)?;
        } else {
            // 只有单次调用需要收集返回值。不可将带工具计划的过渡语作为最终回答。
            *lock(&self.answer) = if !has_tools && reason == "COMPLETE" {
                text.to_owned()
            } else {
                String::new()
            };
        }
        Ok(())
    }

    fn on_end(&self, view: &View, reason: &str) {
        if let Some(observer) = &self.observer {
            observer.on_end(view, reason);
        }
    }

    fn on_failure(&self, view: &View, error: &PortError) {
        if let Some(observer) = &self.observer {
            observer.on_failure(view, error);
        }
    }
}

/// 作用域结束时解除端点，提前丢弃只撤销这次输入。
pub struct BoundInput {
    pub(super) owner: Arc<InputPorts>,
    pub(super) ports: Arc<Ports>,
    pub(super) query: String,
    pub(super) finished: AtomicBool,
    pub(super) claimed: AtomicBool,
}

impl BoundInput {
    /// 返回本次绑定生成的唯一输入，不能跨会话或跨实例使用。
    pub fn input(&self) -> Input {
        Input {
            input_id: self.owner.id.clone(),
            text: self.query.clone(),
            reply_to: None,
            remaining: Duration::from_secs(300),
            // 普通语音先排队，实时模型只有显式声明可中断的工具才参与抢占。
            attributes: match &self.owner.voice {
                None => Attributes::new(),
                Some(voice) => match voice
                    .fc
                    .interruptible_tool()
                    .filter(|t| !t.trim().is_empty())
                {
                    None => {
                        Attributes::from([(Input::PREEMPT_ACTIVE_ROUND.into(), "false".into())])
                    }
                    Some(name) => Attributes::from([
                        (Input::PREEMPT_ACTIVE_ROUND.into(), "true".into()),
                        (Input::REJOIN_TOOL.into(), name.into()),
                    ]),
                },
            },
        }
    }

    /// 通过会话模型端口执行一次只读语音判定。通过后由 PRE 匹配器复用答案。
    ///
    /// # Errors
    /// 非语音、已绑定正式拒识器、已提交、重复判定、会话取消或模型调用失败时返回错误。
    pub async fn evaluate(&self) -> Result<Answer, BaseError> {
        if self.owner.voice.is_none()
            || self
                .owner
                .reply
                .observer
                .as_ref()
                .and_then(|o| o.rejection_matcher())
                .is_some()
            || self.claimed.swap(true, Ordering::AcqRel)
        {
            return Err(controller_error("expected an unevaluated voice input"));
        }
        let review = self.owner.session.evaluate(self.input());
        let mut response = tokio::select! {
            biased;
            _ = self.owner.cancelled.cancelled() => return Err(controller_error("input cancelled")),
            answer = review => answer.map_err(controller_error)?,
        };
        if response.text == voice::VOICE_REJECT_SENTINEL
            || (response.silent && response.calls.is_empty())
        {
            response.text = voice::VOICE_REJECT_SENTINEL.into();
            self.finished.store(true, Ordering::Release);
            return Ok(response);
        }
        self.owner
            .accepted
            .set(response.clone())
            .map_err(|_| controller_error("duplicate voice decision"))?;
        Ok(response)
    }

    /// 消费本次绑定并向原会话提交正式输入。音频和拒识器在用户轮内并发调度。
    /// 已显式请求只读判定的调用方须等待该判定通过，普通输入无需判定。
    ///
    /// # Errors
    /// 需要在 Tokio 运行时中调用。缺少运行时、显式判定未通过、已被取消或宿主放弃时不投递输入。
    pub fn submit(self: Arc<Self>) -> Result<RequestReceipt, BaseError> {
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| controller_error("submit requires a Tokio runtime"))?;
        // 显式判定与直接提交竞争同一份录音。只有已完成的兼容判定可以转交缓存答案。
        if self.claimed.swap(true, Ordering::AcqRel) && self.owner.accepted.get().is_none() {
            return Err(controller_error("missing accepted voice decision"));
        }
        if let Some(observer) = &self.owner.reply.observer {
            if !observer.before_submit().map_err(controller_error)? {
                return Err(controller_error("input rejected by observer"));
            }
        }
        if self.owner.cancelled.is_cancelled() || self.finished.swap(true, Ordering::AcqRel) {
            return Err(controller_error("input is no longer available"));
        }
        let request = self.owner.session.submit(self.input());
        let pending = request.clone();
        runtime.spawn(async move {
            pending.completed().await;
            drop(self);
        });
        Ok(request)
    }

    pub(crate) async fn finish(self, request: RequestReceipt) -> Result<Value, BaseError> {
        let receipt = request.completed().await;
        self.finished.store(true, Ordering::Release);
        if self.owner.cancelled.is_cancelled()
            || self.owner.reply.interrupted.load(Ordering::Acquire)
            || matches!(receipt.status.as_str(), "CANCELLED" | "INTERRUPTED")
        {
            return Ok(json!({"result_type":"cancelled","output":""}));
        }
        if receipt.status != "COMMITTED" {
            return Err(controller_error(if receipt.reason.is_empty() {
                receipt.status
            } else {
                receipt.reason
            }));
        }
        let reply = &self.owner.reply;
        if self.owner.voice.is_some() {
            if let Some(reason) = reply.rejected_by.get() {
                return Ok(json!({"result_type":"reject","reason":reason,"output":""}));
            }
        }
        let mut body = json!({"result_type":"answer"});
        if reply.observer.is_none() && reply.seq.load(Ordering::Acquire) == 0 {
            body["output"] = Value::String(std::mem::take(&mut *lock(&reply.answer)));
        }
        Ok(body)
    }
}

impl Drop for BoundInput {
    fn drop(&mut self) {
        if !self.finished.load(Ordering::Acquire) {
            self.owner.cancel("input dropped");
        }
        self.ports.remove(self.owner.id());
    }
}
