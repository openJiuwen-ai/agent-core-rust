//! 本地 Rail、模型、工具和输出共享的一次输入绑定。没有新的会话调度器。
use super::*;

pub(crate) type Delivery = Arc<dyn Fn(&View, u64, &str, &str) + Send + Sync>;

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
    pub(super) cancelled: CancellationToken,
}

#[async_trait]
impl SessionObserver for LocalReply {
    async fn on_segment(&self, _: &View, _: u64, delta: &str) -> PortResult<()> {
        if self.cancelled.is_cancelled() {
            return Ok(());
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
        if let Some(observer) = &self.observer {
            // 持续会话的正文只沿端点交付。宿主自行决定是否展示过渡语、空段和后台答复。
            observer(view, cursor, reason, text);
        } else {
            // 只有单次调用需要收集返回值。不可将带工具计划的过渡语作为最终回答。
            let has_tools = view
                .environment
                .get("committedToolCount")
                .is_some_and(|n| n != "0");
            *lock(&self.answer) = if !has_tools && reason == "COMPLETE" {
                text.to_owned()
            } else {
                String::new()
            };
        }
        Ok(())
    }
}

/// 作用域结束时解除端点，提前丢弃只撤销这次输入。
pub(crate) struct BoundInput {
    pub(super) owner: Arc<InputPorts>,
    pub(super) ports: Arc<Ports>,
    pub(super) query: String,
    pub(super) finished: bool,
}

impl BoundInput {
    pub(crate) fn input(&self) -> Input {
        Input {
            input_id: self.owner.id.clone(),
            text: self.query.clone(),
            reply_to: None,
            remaining: Duration::from_secs(300),
            attributes: Attributes::new(),
        }
    }

    // 语音预判使用正式会话的只读历史和容量池，拒识时不投递输入。
    pub(crate) async fn accept(&mut self) -> Result<bool, BaseError> {
        let Some(voice) = &self.owner.voice else {
            return Ok(true);
        };
        let review = self.owner.session.evaluate(|history| async move {
            let prior = context::voice_messages(&history, &history);
            voice::review_audio(voice, &prior)
                .await
                .map_err(|e| PortError::invalid(e.to_string()))
        });
        let response = tokio::select! {
            biased;
            _ = self.owner.cancelled.cancelled() => return Err(controller_error("input cancelled")),
            answer = tokio::time::timeout(Duration::from_secs(300), review) =>
                answer.map_err(|_| controller_error("voice decision timeout"))?.map_err(controller_error)?,
        };
        let text = text(&response.content);
        if text == voice::VOICE_REJECT_SENTINEL {
            self.finished = true;
            return Ok(false);
        }
        self.owner
            .accepted
            .set(Answer {
                text,
                calls: plan(response.tool_calls.unwrap_or_default()),
                ..Default::default()
            })
            .map_err(|_| controller_error("duplicate voice decision"))?;
        Ok(true)
    }

    pub(crate) async fn finish(mut self, request: RequestReceipt) -> Result<Value, BaseError> {
        let receipt = request.completed().await;
        self.finished = true;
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
        let mut body = json!({"result_type":"answer"});
        let reply = &self.owner.reply;
        if reply.observer.is_none() && reply.seq.load(Ordering::Acquire) == 0 {
            body["output"] = Value::String(std::mem::take(&mut *lock(&reply.answer)));
        }
        Ok(body)
    }
}

impl Drop for BoundInput {
    fn drop(&mut self) {
        if !self.finished {
            self.owner.cancel("input dropped");
        }
        self.ports.remove(self.owner.id());
    }
}
