//! 同一会话内只有已接受的输入才写入历史。试探打断的音频在临时会话中判定。
use super::*;

const CANDIDATE_PREFIX: &str = "voice-candidate/";

pub(super) fn candidate_scope(mut scope: Scope, task: &str) -> Scope {
    scope.device_id = format!("{CANDIDATE_PREFIX}{task}");
    scope
}

pub(super) fn is_candidate(scope: &Scope) -> bool {
    scope.device_id.starts_with(CANDIDATE_PREFIX)
}

pub(super) struct History {
    candidate: bool,
    id: String,
    writer: Option<Arc<checkpoint::Writer>>,
    ports: Arc<Ports>,
}

impl History {
    pub(super) fn new(scope: &Scope, ports: Arc<Ports>) -> Self {
        let candidate = is_candidate(scope);
        Self {
            candidate,
            id: scope.session_id.clone(),
            writer: if candidate || !ports.config.session_checkpoint {
                None
            } else {
                ports.checkpoints.get(&scope.session_id)
            },
            ports,
        }
    }
}

#[async_trait]
impl Context for History {
    async fn load(&self, minimum: u64) -> PortResult<Snapshot> {
        let mut snapshot = Snapshot::default();
        if self.candidate {
            snapshot.history = lock(&self.ports.voice_history)
                .get(&self.id)
                .cloned()
                .unwrap_or_default();
        } else if let Some(writer) = &self.writer {
            snapshot = writer.load(minimum).await?;
            lock(&self.ports.voice_history).insert(self.id.clone(), snapshot.history.clone());
        } else if self.ports.config.session_checkpoint {
            return Err(PortError::invalid("missing duplex checkpoint binding"));
        }
        Ok(snapshot)
    }

    fn process(&self, write: &Write, origin: &View) -> PortResult<Vec<Message>> {
        if self.candidate {
            return Ok(write.segment.clone());
        }
        // 端侧文字和音频共用会话。候选音频也必须看到文字轮次已提交的历史。
        let history = match &self.writer {
            Some(writer) => writer.publish(write)?,
            None => origin
                .history
                .iter()
                .chain(&write.segment)
                .cloned()
                .collect(),
        };
        lock(&self.ports.voice_history).insert(self.id.clone(), history);
        if let Some(plan) = write.segment.last().filter(|row| !row.calls.is_empty()) {
            let turn = self.ports.turn(origin)?;
            if turn.voice.is_some() {
                turn.voice_plan
                    .get_or_init(|| plan.calls.iter().map(host_call).collect());
            }
            lock(&self.ports.active)
                .groups
                .insert(write.commit_id.clone(), Arc::downgrade(&turn));
        }
        Ok(write.segment.clone())
    }

    async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        match &self.writer {
            Some(writer) => writer.persist(write).await,
            None => MemoryContext.persist(write).await,
        }
    }

    async fn lookup(&self, commit: &str) -> PortResult<Receipts> {
        match &self.writer {
            Some(writer) => writer.lookup(commit).await,
            None => MemoryContext.lookup(commit).await,
        }
    }
}

#[async_trait]
impl Hooks for Ports {
    async fn after_round(
        &self,
        input: RoundInput,
        answer: Answer,
        completion: Completion,
        _live: Live,
    ) -> PortResult<Answer> {
        if !is_candidate(&input.view.scope) || completion.kind != "COMPLETE" {
            return Ok(answer);
        }
        // 只保留已胜出的候选，正式会话提交之前不可播报、执行工具或修改共享历史。
        self.turn(&input.view)?
            .candidate
            .set(answer)
            .map_err(|_| PortError::invalid("duplicate voice decision"))?;
        Ok(Answer {
            silent: true,
            ..Default::default()
        })
    }
}

#[async_trait]
impl Matcher for Ports {
    async fn match_input(&self, input: RoundInput) -> PortResult<Match> {
        if input.view.source != "U" {
            return Ok(Match::Miss);
        }
        // 被接受的语音决定只能复用一次，不能再发起一次音频推理。
        let turn = self.turn(&input.view)?;
        match turn.candidate.get() {
            Some(answer) => Ok(Match::Hit {
                answer: answer.clone(),
                covered_ids: HashSet::new(),
            }),
            None => Ok(Match::Miss),
        }
    }
}

/// 原始工具回执保留 JSON 字符串的引号，只有投影到模型时才对其解码。
pub(super) fn raw_message(row: &Message) -> BaseMessage {
    BaseMessage {
        role: match row.role.as_str() {
            "U" => "user",
            "T" => "tool",
            _ => "assistant",
        }
        .into(),
        content: Value::String(row.content.clone()),
        name: None,
        tool_call_id: row.call_id.clone(),
        tool_calls: (!row.calls.is_empty()).then(|| row.calls.iter().map(host_call).collect()),
        reasoning_content: None,
        metadata: None,
    }
}

pub(super) fn base(row: &Message, history: &[Message]) -> BaseMessage {
    let mut message = raw_message(row);
    message.name = row.call_id.as_ref().and_then(|id| {
        history
            .iter()
            .rev()
            .flat_map(|m| &m.calls)
            .find(|c| &c.call_id == id)
            .map(|c| c.name.clone())
    });
    if row.role == "T" {
        if let Ok(text) = serde_json::from_str::<String>(&row.content) {
            message.content = Value::String(text);
        }
    }
    message
}

pub(super) fn messages(input: &RoundInput, system: &str, voice: bool) -> Vec<BaseMessage> {
    let history = &input.view.history;
    let mut messages = Vec::with_capacity(history.len() + input.input.len() + 1);
    if !system.trim().is_empty() {
        messages.push(BaseMessage {
            role: "system".into(),
            content: Value::String(system.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        });
    }
    messages.extend(
        history
            .iter()
            .chain(&input.input)
            // 语音摘要只处理真实回执。窗口占位保留在会话中供后续真实结果替换。
            .filter(|row| !voice || !row.progress)
            .map(|row| base(row, history)),
    );
    messages
}
